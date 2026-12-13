//! Raw deflate data (RFC 1951), the compression inside zlib, gzip, zip and PNG.
//!
//! [`deflate`] finds repeats with hash chains (and lazy matching, apart from
//! [`Compression::Fast`]), then writes each block whichever way is smallest: with Huffman
//! codes built for that block, with the fixed codes, or stored as is. [`inflate`] reads any
//! valid deflate data, up to a size limit the caller sets.

use crate::bits::{BitReader, BitWriter};
use crate::error::Fault;
use crate::huffman::{CodeKind, Decoder, Shape};
use crate::{Error, Result};

/// How hard [`deflate`] (and the zlib and gzip `compress` functions) look for repeats.
///
/// `Fast`, `Default` and `Best` are the three named presets. `Level` takes zlib's numeric
/// scale, the one tools like git configure: `Level(0)` stores the data uncompressed, and
/// `Level(1)` to `Level(9)` run from quickest to smallest, searching the way zlib's levels
/// of the same number do. Levels above 9 count as 9.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Compression {
	/// Quickest: the first few candidates, no lazy matching.
	Fast,
	#[default]
	Default,
	/// Smallest output: longer searches.
	Best,
	/// zlib's numeric level: 0 (stored, no compression) to 9 (smallest).
	Level(u8),
}

/// How the matcher searches at one level.
#[derive(Clone, Copy)]
struct Params {
	/// Candidates to try per position.
	max_chain: usize,
	/// Lazy matching, tried when the match found is shorter than this; `None` is greedy.
	max_lazy: Option<usize>,
	/// Stop searching once a match is this long.
	nice: usize,
}

impl Compression {
	/// True when the data is to be stored as is, with no search at all.
	fn stored(self) -> bool {
		self == Compression::Level(0)
	}

	fn params(self) -> Params {
		let p = |max_chain, max_lazy, nice| Params { max_chain, max_lazy, nice };
		match self {
			Compression::Fast => p(8, None, 32),
			Compression::Default => p(128, Some(32), 128),
			Compression::Best => p(1024, Some(32), MAX_MATCH),
			// After zlib's configuration table (deflate.c): its chain and nice lengths, and
			// its lazy-match limits for the levels that match lazily. Level 0 never searches.
			Compression::Level(0 | 1) => p(4, None, 8),
			Compression::Level(2) => p(8, None, 16),
			Compression::Level(3) => p(32, None, 32),
			Compression::Level(4) => p(16, Some(4), 16),
			Compression::Level(5) => p(32, Some(16), 32),
			Compression::Level(6) => p(128, Some(16), 128),
			Compression::Level(7) => p(256, Some(32), 128),
			Compression::Level(8) => p(1024, Some(128), MAX_MATCH),
			Compression::Level(_) => p(4096, Some(MAX_MATCH), MAX_MATCH),
		}
	}

	/// The 2-bit level hint in a zlib header (0 quickest to 3 smallest), set as zlib sets it.
	pub(crate) fn zlib_hint(self) -> u8 {
		match self {
			Compression::Fast | Compression::Level(0 | 1) => 0,
			Compression::Level(2..=5) => 1,
			Compression::Default | Compression::Level(6) => 2,
			Compression::Best | Compression::Level(_) => 3,
		}
	}

	/// gzip's XFL byte: 4 for the quickest level, 2 for the smallest, otherwise 0, as gzip
	/// sets it.
	pub(crate) fn gzip_xfl(self) -> u8 {
		match self {
			Compression::Fast | Compression::Level(1) => 4,
			Compression::Best | Compression::Level(9..) => 2,
			_ => 0,
		}
	}
}

// ---------- the format's tables ----------

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] =
	[1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
/// The order code-length code lengths are sent in.
const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

const END_OF_BLOCK: usize = 256;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const WINDOW: usize = 32768;

fn fixed_lit_lengths() -> [u8; 288] {
	let mut l = [8u8; 288];
	l[144..256].fill(9);
	l[256..280].fill(7);
	l
}

/// Every fixed distance code is 5 bits long.
const FIXED_DISTANCE_LENGTH: u8 = 5;
const FIXED_DIST_LENGTHS: [u8; 30] = [FIXED_DISTANCE_LENGTH; 30];
/// Literal/length symbols that can occur (286 and 287 never do), and distance symbols (30
/// and 31 never do).
const LITERAL_SYMBOLS: usize = 286;
const DISTANCE_SYMBOLS: usize = 30;

// ---------- compression ----------

/// One LZ77 symbol: a literal byte (`dist == 0`) or a repeat of `len` bytes from `dist` back.
#[derive(Clone, Copy)]
struct Symbol {
	len: u16,
	dist: u16,
}

/// Symbols per block. Each block gets its own Huffman codes, so smaller blocks adapt to
/// changing data, at the cost of more headers.
const BLOCK_SYMBOLS: usize = 1 << 15;

/// Compress `data` into raw deflate data, with no zlib wrapper.
pub fn deflate(data: &[u8], level: Compression) -> Vec<u8> {
	let mut w = BitWriter::default();
	if level.stored() {
		write_stored(&mut w, data, true);
		return w.finish();
	}
	let mut m = Matcher::new(data, level);
	let mut syms = Vec::with_capacity(BLOCK_SYMBOLS);
	let mut block_start = 0;
	let mut i = 0;
	let max_lazy = level.params().max_lazy;
	while i < data.len() {
		let (len, dist) = m.find(i);
		m.insert(i);
		if len >= MIN_MATCH {
			// Lazy matching: if the next position starts a longer match, take this byte
			// as a literal instead.
			if max_lazy.is_some_and(|max| len < max) && i + 1 < data.len() && m.find(i + 1).0 > len {
				syms.push(Symbol { len: data[i] as u16, dist: 0 });
				i += 1;
			} else {
				syms.push(Symbol { len: len as u16, dist: dist as u16 });
				for k in i + 1..i + len {
					m.insert(k);
				}
				i += len;
			}
		} else {
			syms.push(Symbol { len: data[i] as u16, dist: 0 });
			i += 1;
		}
		if syms.len() >= BLOCK_SYMBOLS {
			write_block(&mut w, &syms, &data[block_start..i], i == data.len());
			syms.clear();
			block_start = i;
		}
	}
	if !syms.is_empty() || data.is_empty() {
		write_block(&mut w, &syms, &data[block_start..], true);
	}
	w.finish()
}

const HASH_BITS: u32 = 15;
const NONE: usize = usize::MAX;

/// Finds earlier occurrences of the bytes at a position, through chains of positions that
/// share a hash of their first three bytes.
struct Matcher<'a> {
	data: &'a [u8],
	head: Vec<usize>,
	prev: Vec<usize>,
	max_chain: usize,
	good_enough: usize,
}

impl<'a> Matcher<'a> {
	fn new(data: &'a [u8], level: Compression) -> Self {
		let Params { max_chain, nice: good_enough, .. } = level.params();
		Matcher { data, head: vec![NONE; 1 << HASH_BITS], prev: vec![NONE; WINDOW], max_chain, good_enough }
	}

	fn hash(&self, i: usize) -> usize {
		let d = self.data;
		let v = (d[i] as u32) << 16 | (d[i + 1] as u32) << 8 | d[i + 2] as u32;
		(v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
	}

	fn insert(&mut self, i: usize) {
		if i + MIN_MATCH <= self.data.len() {
			let h = self.hash(i);
			self.prev[i % WINDOW] = self.head[h];
			self.head[h] = i;
		}
	}

	/// The longest earlier match for the bytes at `i` as (length, distance), or length 0.
	fn find(&self, i: usize) -> (usize, usize) {
		let d = self.data;
		if i + MIN_MATCH > d.len() {
			return (0, 0);
		}
		let max_len = MAX_MATCH.min(d.len() - i);
		let (mut best_len, mut best_dist) = (0, 0);
		let mut cand = self.head[self.hash(i)];
		let mut tries = self.max_chain;
		while cand != NONE && cand < i && i - cand <= WINDOW && tries > 0 {
			tries -= 1;
			// Only a candidate that beats the best so far is worth comparing in full.
			if d[cand + best_len.min(max_len - 1)] == d[i + best_len.min(max_len - 1)] {
				let len = d[cand..cand + max_len].iter().zip(&d[i..i + max_len]).take_while(|(a, b)| a == b).count();
				if len > best_len {
					(best_len, best_dist) = (len, i - cand);
					if len >= self.good_enough.min(max_len) {
						break;
					}
				}
			}
			let next = self.prev[cand % WINDOW];
			// A slot overwritten by a newer position ends the chain.
			if next == NONE || next >= cand {
				break;
			}
			cand = next;
		}
		if best_len >= MIN_MATCH { (best_len, best_dist) } else { (0, 0) }
	}
}

fn len_code(len: usize) -> usize {
	LEN_BASE.partition_point(|&b| b as usize <= len) - 1
}

fn dist_code(dist: usize) -> usize {
	DIST_BASE.partition_point(|&b| b as usize <= dist) - 1
}

/// Write one block covering `raw` (the input bytes its `syms` encode), whichever way is smallest.
fn write_block(w: &mut BitWriter, syms: &[Symbol], raw: &[u8], last: bool) {
	let mut lit_freq = [0u32; 286];
	let mut dist_freq = [0u32; 30];
	for s in syms {
		if s.dist == 0 {
			lit_freq[s.len as usize] += 1;
		} else {
			lit_freq[257 + len_code(s.len as usize)] += 1;
			dist_freq[dist_code(s.dist as usize)] += 1;
		}
	}
	lit_freq[END_OF_BLOCK] += 1;

	let lit_lens = code_lengths(&lit_freq, 15);
	let dist_lens = code_lengths(&dist_freq, 15);
	let header = DynamicHeader::new(&lit_lens, &dist_lens);
	let dynamic_bits = 3 + header.bits() + data_bits(syms, &lit_lens, &dist_lens);
	let fixed_lit = fixed_lit_lengths();
	let fixed_bits = 3 + data_bits(syms, &fixed_lit, &FIXED_DIST_LENGTHS);
	// Each stored chunk: 3 header bits, up to 7 bits of padding, LEN and NLEN, the bytes.
	let stored_bits = raw.len().div_ceil(65535).max(1) * (3 + 7 + 32) + raw.len() * 8;

	if stored_bits < dynamic_bits.min(fixed_bits) {
		write_stored(w, raw, last);
	} else if fixed_bits <= dynamic_bits {
		w.bits(last as u32, 1);
		w.bits(1, 2);
		write_data(w, syms, &fixed_lit, &FIXED_DIST_LENGTHS);
	} else {
		w.bits(last as u32, 1);
		w.bits(2, 2);
		header.write(w);
		write_data(w, syms, &lit_lens, &dist_lens);
	}
}

/// Write `raw` as stored blocks of up to 65535 bytes each (one empty block if it's empty).
fn write_stored(w: &mut BitWriter, raw: &[u8], last: bool) {
	let chunks: Vec<&[u8]> = if raw.is_empty() { vec![raw] } else { raw.chunks(65535).collect() };
	for (k, chunk) in chunks.iter().enumerate() {
		w.bits((last && k == chunks.len() - 1) as u32, 1);
		w.bits(0, 2);
		w.align();
		w.bits(chunk.len() as u32, 16);
		w.bits(!(chunk.len() as u32) & 0xFFFF, 16);
		w.bytes(chunk);
	}
}

fn data_bits(syms: &[Symbol], lit_lens: &[u8], dist_lens: &[u8]) -> usize {
	let mut bits = lit_lens[END_OF_BLOCK] as usize;
	for s in syms {
		if s.dist == 0 {
			bits += lit_lens[s.len as usize] as usize;
		} else {
			let lc = len_code(s.len as usize);
			let dc = dist_code(s.dist as usize);
			bits += (lit_lens[257 + lc] + LEN_EXTRA[lc] + dist_lens[dc] + DIST_EXTRA[dc]) as usize;
		}
	}
	bits
}

fn write_data(w: &mut BitWriter, syms: &[Symbol], lit_lens: &[u8], dist_lens: &[u8]) {
	let lit_codes = canonical_codes(lit_lens);
	let dist_codes = canonical_codes(dist_lens);
	for s in syms {
		if s.dist == 0 {
			let l = s.len as usize;
			w.bits(lit_codes[l] as u32, lit_lens[l] as u32);
		} else {
			let lc = len_code(s.len as usize);
			w.bits(lit_codes[257 + lc] as u32, lit_lens[257 + lc] as u32);
			w.bits((s.len - LEN_BASE[lc]) as u32, LEN_EXTRA[lc] as u32);
			let dc = dist_code(s.dist as usize);
			w.bits(dist_codes[dc] as u32, dist_lens[dc] as u32);
			w.bits((s.dist - DIST_BASE[dc]) as u32, DIST_EXTRA[dc] as u32);
		}
	}
	w.bits(lit_codes[END_OF_BLOCK] as u32, lit_lens[END_OF_BLOCK] as u32);
}

/// A dynamic block's header: the code lengths of both codes, run-length encoded and then
/// Huffman coded themselves.
struct DynamicHeader {
	hlit: usize,
	hdist: usize,
	/// (code-length symbol 0..=18, its extra bits' value)
	runs: Vec<(u8, u8)>,
	cl_lens: [u8; 19],
	hclen: usize,
}

impl DynamicHeader {
	fn new(lit_lens: &[u8], dist_lens: &[u8]) -> Self {
		let used = |l: &[u8], min: usize| l.iter().rposition(|&x| x != 0).map_or(min, |p| (p + 1).max(min));
		let hlit = used(lit_lens, 257);
		let hdist = used(dist_lens, 1);
		let all: Vec<u8> = lit_lens[..hlit].iter().chain(&dist_lens[..hdist]).copied().collect();
		let runs = run_lengths(&all);
		let mut freq = [0u32; 19];
		for &(sym, _) in &runs {
			freq[sym as usize] += 1;
		}
		let cl_lens = code_lengths(&freq, 7);
		let hclen = CL_ORDER.iter().rposition(|&s| cl_lens[s] != 0).map_or(4, |p| (p + 1).max(4));
		DynamicHeader { hlit, hdist, runs, cl_lens, hclen }
	}

	fn bits(&self) -> usize {
		let runs: usize = self.runs.iter().map(|&(s, _)| self.cl_lens[s as usize] as usize + extra_bits(s) as usize).sum();
		5 + 5 + 4 + 3 * self.hclen + runs
	}

	fn write(&self, w: &mut BitWriter) {
		w.bits((self.hlit - 257) as u32, 5);
		w.bits((self.hdist - 1) as u32, 5);
		w.bits((self.hclen - 4) as u32, 4);
		for &s in &CL_ORDER[..self.hclen] {
			w.bits(self.cl_lens[s] as u32, 3);
		}
		let codes = canonical_codes(&self.cl_lens);
		for &(s, extra) in &self.runs {
			w.bits(codes[s as usize] as u32, self.cl_lens[s as usize] as u32);
			w.bits(extra as u32, extra_bits(s) as u32);
		}
	}
}

fn extra_bits(cl_sym: u8) -> u8 {
	match cl_sym {
		16 => 2,
		17 => 3,
		18 => 7,
		_ => 0,
	}
}

/// Run-length encode code lengths: 16 repeats the previous length 3-6 times, 17 and 18
/// give 3-10 and 11-138 zeros.
fn run_lengths(lens: &[u8]) -> Vec<(u8, u8)> {
	let mut out = Vec::new();
	let mut i = 0;
	while i < lens.len() {
		let v = lens[i];
		let run = lens[i..].iter().take_while(|&&x| x == v).count();
		let mut left = run;
		if v == 0 {
			while left >= 11 {
				let n = left.min(138);
				out.push((18, (n - 11) as u8));
				left -= n;
			}
			if left >= 3 {
				out.push((17, (left - 3) as u8));
				left = 0;
			}
		} else {
			out.push((v, 0));
			left -= 1;
			while left >= 3 {
				let n = left.min(6);
				out.push((16, (n - 3) as u8));
				left -= n;
			}
		}
		out.extend(std::iter::repeat_n((v, 0), left));
		i += run;
	}
	out
}

/// Huffman code lengths for these frequencies, none longer than `limit`. Unused symbols get
/// length 0. At least two symbols always get a code, so every decoder accepts the code.
fn code_lengths<const N: usize>(freq: &[u32; N], limit: u8) -> [u8; N] {
	let mut f = freq.map(u64::from);
	for i in 0..N {
		if f.iter().filter(|&&x| x > 0).count() >= 2 {
			break;
		}
		if f[i] == 0 {
			f[i] = 1;
		}
	}
	loop {
		let lens = huffman_lengths(&f);
		if lens.iter().all(|&l| l <= limit) {
			return lens;
		}
		// Too deep: flatten the frequencies and try again. Halving (rounding up) ends at
		// all ones, a balanced tree, which fits any limit deflate uses.
		for x in f.iter_mut().filter(|x| **x > 0) {
			*x = x.div_ceil(2);
		}
	}
}

/// Optimal (unlimited) Huffman code lengths, using the two-queue method.
fn huffman_lengths<const N: usize>(freq: &[u64; N]) -> [u8; N] {
	let mut leaves: Vec<(u64, usize)> = freq.iter().enumerate().filter(|(_, f)| **f > 0).map(|(i, f)| (*f, i)).collect();
	leaves.sort_unstable();
	let n = leaves.len();
	let mut lens = [0u8; N];
	if n == 0 {
		return lens;
	}
	if n == 1 {
		lens[leaves[0].1] = 1;
		return lens;
	}
	// Nodes 0..n are the leaves, n.. the internal nodes, which are made in order of weight.
	let mut weight: Vec<u64> = leaves.iter().map(|l| l.0).chain(std::iter::repeat_n(0, n - 1)).collect();
	let mut parent = vec![0usize; 2 * n - 1];
	let (mut next_leaf, mut next_inner) = (0, n);
	for k in n..2 * n - 1 {
		let mut take = || {
			if next_leaf < n && (next_inner >= k || weight[next_leaf] <= weight[next_inner]) {
				next_leaf += 1;
				next_leaf - 1
			} else {
				next_inner += 1;
				next_inner - 1
			}
		};
		let (a, b) = (take(), take());
		weight[k] = weight[a] + weight[b];
		parent[a] = k;
		parent[b] = k;
	}
	let mut depth = vec![0u8; 2 * n - 1];
	for k in (0..2 * n - 2).rev() {
		depth[k] = depth[parent[k]] + 1;
	}
	for (x, &(_, sym)) in leaves.iter().enumerate() {
		lens[sym] = depth[x];
	}
	lens
}

/// Each symbol's canonical code, bit-reversed for the writer (see [`Shape::reversed_codes`]).
fn canonical_codes(lens: &[u8]) -> Vec<u16> {
	Shape::new(lens).reversed_codes(lens)
}

// ---------- decompression ----------

/// Decompress raw deflate data, refusing to produce more than `max_len` bytes. Bytes after
/// the final block are ignored.
pub fn inflate(data: &[u8], max_len: usize) -> Result<Vec<u8>> {
	inflate_counted(data, max_len).map(|(out, _)| out)
}

/// Like [`inflate`], also giving how many input bytes the deflate data took up, so a caller
/// can find what follows it (as in a git pack, which doesn't record compressed lengths).
pub fn inflate_counted(data: &[u8], max_len: usize) -> Result<(Vec<u8>, usize)> {
	let mut out = Vec::new();
	let end = inflate_into(data, 0, &mut out, max_len, usize::MAX)?;
	Ok((out, end))
}

/// At least the first `want` bytes the deflate data decompresses to (all of them, if there
/// are fewer), decoding no further than that: enough to read a header at the start of a large
/// stream without decompressing the rest. Errors past the point where it stops go unnoticed.
pub fn inflate_prefix(data: &[u8], want: usize, max_len: usize) -> Result<Vec<u8>> {
	let mut out = Vec::new();
	inflate_into(data, 0, &mut out, max_len, want)?;
	Ok(out)
}

/// How much output to make room for at the start: all of it when the limit is the size the
/// caller expects (as a git pack's entries give it), and no more than this when it's only a
/// bound.
const FIRST_RESERVE: usize = 1 << 16;

/// Decompress the deflate data starting at byte `start` of `data`, appending to `out`, until
/// the final block ends or `out` holds at least `stop` bytes. `out` may never hold more than
/// `max_len` bytes. Gives the position just past the input read; errors give positions in
/// `data`.
pub(crate) fn inflate_into(data: &[u8], start: usize, out: &mut Vec<u8>, max_len: usize, stop: usize) -> Result<usize> {
	let mut r = BitReader::new(data, start);
	out.reserve(max_len.min(stop).saturating_sub(out.len()).min(FIRST_RESERVE));
	loop {
		let last = r.bits(1)? == 1;
		match r.bits(2)? {
			0 => {
				r.align();
				let len = r.u16_le()?;
				if r.u16_le()? != !len {
					return Err(Error::corrupt(r.used() - 4, Fault::StoredLengthCheck));
				}
				let bytes = r.take(len as usize)?;
				if out.len() + bytes.len() > max_len {
					return Err(Error::TooLarge { limit: max_len });
				}
				out.extend_from_slice(bytes);
			}
			1 => {
				let (lit, dist) = fixed_codes();
				inflate_block(&mut r, out, lit, dist, max_len, stop)?;
			}
			2 => {
				let (lit, dist) = read_dynamic_codes(&mut r)?;
				inflate_block(&mut r, out, &lit, &dist, max_len, stop)?;
			}
			_ => return Err(Error::corrupt(r.used(), Fault::ReservedBlockType)),
		}
		if last || out.len() >= stop {
			return Ok(r.used());
		}
	}
}

/// The fixed codes, built once. The distance code has all 32 symbols so that it's complete;
/// 30 and 31 decode, and are refused as symbols.
fn fixed_codes() -> (&'static Decoder, &'static Decoder) {
	static FIXED: std::sync::OnceLock<(Decoder, Decoder)> = std::sync::OnceLock::new();
	let (lit, dist) = FIXED.get_or_init(|| {
		let lit = Decoder::new(&fixed_lit_lengths(), CodeKind::Literals).expect("the fixed literal/length code is complete");
		let dist = Decoder::new(&[FIXED_DISTANCE_LENGTH; 32], CodeKind::Distances).expect("the fixed distance code is complete");
		(lit, dist)
	});
	(lit, dist)
}

/// A dynamic block's header (RFC 1951 §3.2.7): its two codes.
fn read_dynamic_codes(r: &mut BitReader) -> Result<(Decoder, Decoder)> {
	let hlit = r.bits(5)? as usize + 257;
	let hdist = r.bits(5)? as usize + 1;
	let hclen = r.bits(4)? as usize + 4;
	if hlit > LITERAL_SYMBOLS || hdist > DISTANCE_SYMBOLS {
		return Err(Error::corrupt(r.used(), Fault::TooManyCodes));
	}
	let mut cl_lens = [0u8; 19];
	for &s in &CL_ORDER[..hclen] {
		cl_lens[s] = r.bits(3)? as u8;
	}
	let cl = Decoder::new(&cl_lens, CodeKind::CodeLengths).map_err(|f| Error::corrupt(r.used(), f))?;
	let mut lens = [0u8; LITERAL_SYMBOLS + DISTANCE_SYMBOLS];
	let lens = &mut lens[..hlit + hdist];
	let mut i = 0;
	while i < lens.len() {
		let sym = cl.decode(r)?;
		let (value, repeat) = match sym {
			0..=15 => (sym as u8, 1),
			16 => {
				let Some(&prev) = i.checked_sub(1).map(|p| &lens[p]) else {
					return Err(Error::corrupt(r.used(), Fault::RepeatWithNoLength));
				};
				(prev, 3 + r.bits(2)? as usize)
			}
			17 => (0, 3 + r.bits(3)? as usize),
			_ => (0, 11 + r.bits(7)? as usize),
		};
		if i + repeat > lens.len() {
			return Err(Error::corrupt(r.used(), Fault::LengthsOverrun));
		}
		lens[i..i + repeat].fill(value);
		i += repeat;
	}
	if lens[END_OF_BLOCK] == 0 {
		return Err(Error::corrupt(r.used(), Fault::NoEndOfBlock));
	}
	let lit = Decoder::new(&lens[..hlit], CodeKind::Literals).map_err(|f| Error::corrupt(r.used(), f))?;
	let dist = Decoder::new(&lens[hlit..], CodeKind::Distances).map_err(|f| Error::corrupt(r.used(), f))?;
	Ok((lit, dist))
}

/// Decode one block into `out`, returning early once it holds at least `stop` bytes.
fn inflate_block(r: &mut BitReader, out: &mut Vec<u8>, lit: &Decoder, dist: &Decoder, max_len: usize, stop: usize) -> Result<()> {
	loop {
		if out.len() >= stop {
			return Ok(());
		}
		let sym = lit.decode(r)? as usize;
		if sym < 256 {
			if out.len() >= max_len {
				return Err(Error::TooLarge { limit: max_len });
			}
			out.push(sym as u8);
			continue;
		}
		if sym == END_OF_BLOCK {
			return Ok(());
		}
		let lc = sym - 257;
		if lc >= LEN_BASE.len() {
			return Err(Error::corrupt(r.used(), Fault::InvalidSymbol));
		}
		let len = LEN_BASE[lc] as usize + r.bits(LEN_EXTRA[lc] as u32)? as usize;
		let dc = dist.decode(r)? as usize;
		if dc >= DISTANCE_SYMBOLS {
			return Err(Error::corrupt(r.used(), Fault::InvalidSymbol));
		}
		let d = DIST_BASE[dc] as usize + r.bits(DIST_EXTRA[dc] as u32)? as usize;
		if d > out.len() {
			return Err(Error::corrupt(r.used(), Fault::DistanceBeforeStart));
		}
		if out.len() + len > max_len {
			return Err(Error::TooLarge { limit: max_len });
		}
		let start = out.len() - d;
		if d >= len {
			out.extend_from_within(start..start + len);
		} else if d == 1 {
			let b = out[start];
			out.resize(out.len() + len, b);
		} else {
			// Overlapping: the repeat is the last `d` bytes over and over.
			let mut left = len;
			while left > 0 {
				let n = left.min(d);
				out.extend_from_within(start..start + n);
				left -= n;
			}
		}
	}
}

/// The named presets and every numeric level, for tests to loop over.
#[cfg(test)]
pub(crate) fn every_level() -> Vec<Compression> {
	let mut levels = vec![Compression::Fast, Compression::Default, Compression::Best];
	levels.extend((0..=10).map(Compression::Level));
	levels
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn level_zero_stores() {
		let data = noise(200_000, 5);
		let raw = deflate(&data, Compression::Level(0));
		// Four stored blocks, 5 header bytes each.
		assert_eq!(raw.len(), data.len() + 4 * 5);
		assert_eq!(inflate(&raw, data.len()).unwrap(), data);
		assert_eq!(deflate(b"", Compression::Level(0)), [0x01, 0x00, 0x00, 0xFF, 0xFF]);
		// Even repeats aren't searched for.
		assert_eq!(deflate(&[7; 1000], Compression::Level(0)).len(), 1005);
	}

	#[test]
	fn higher_levels_are_no_bigger() {
		let text: Vec<u8> = (0..3000u32).flat_map(|i| format!("line {} of {}; ", i % 97, i % 13).into_bytes()).collect();
		for data in [screenish(300, 200), text] {
			let sizes: Vec<usize> = (1..=9).map(|n| deflate(&data, Compression::Level(n)).len()).collect();
			// Allow a little noise between neighbouring levels, but the ends must be ordered.
			assert!(sizes[8] <= sizes[0], "level sizes {sizes:?}");
			assert!(sizes[8] < data.len() / 4, "level sizes {sizes:?} of {}", data.len());
		}
		assert_eq!(deflate(b"x", Compression::Level(200)), deflate(b"x", Compression::Level(9)));
	}

	#[test]
	fn counts_what_it_used() {
		let mut d = deflate(b"hello hello hello", Compression::Default);
		let len = d.len();
		d.extend(b"trailing");
		assert_eq!(inflate_counted(&d, 100).unwrap(), (b"hello hello hello".to_vec(), len));
	}

	/// Deterministic noise, which doesn't compress.
	fn noise(len: usize, mut seed: u64) -> Vec<u8> {
		(0..len)
			.map(|_| {
				seed ^= seed << 13;
				seed ^= seed >> 7;
				seed ^= seed << 17;
				seed as u8
			})
			.collect()
	}

	/// Something like a screenshot: flat areas, gradients, repeated rows, a little noise.
	fn screenish(width: usize, height: usize) -> Vec<u8> {
		let speck = noise(width * height, 7);
		let mut out = Vec::with_capacity(width * height * 4);
		for y in 0..height {
			for x in 0..width {
				let px = if y < height / 4 {
					[240, 240, 240, 255]
				} else if x < width / 3 {
					[(x * 255 / width) as u8, (y * 255 / height) as u8, 128, 255]
				} else if speck[y * width + x] < 8 {
					[speck[y * width + x], 0, 0, 255]
				} else {
					[30, 30, 30, 255]
				};
				out.extend(px);
			}
		}
		out
	}

	fn samples() -> Vec<(&'static str, Vec<u8>)> {
		let text = "the quick brown fox jumps over the lazy dog; ".repeat(400).into_bytes();
		vec![
			("empty", vec![]),
			("one byte", vec![42]),
			("two bytes", vec![1, 2]),
			("hello", b"hello".to_vec()),
			("zeros", vec![0; 1 << 20]),
			("text", text),
			("noise", noise(200_000, 1)),
			("short noise", noise(100, 3)),
			("screen", screenish(300, 200)),
			("all bytes", (0..=255u8).cycle().take(70_000).collect()),
		]
	}

	#[test]
	fn round_trips_at_every_level() {
		for level in crate::deflate::every_level() {
			for (name, data) in samples() {
				let raw = deflate(&data, level);
				assert_eq!(inflate(&raw, data.len()).as_deref(), Ok(&data[..]), "{name} at {level:?}");
			}
		}
	}

	#[test]
	fn compresses() {
		assert!(deflate(&vec![0; 1 << 20], Compression::Default).len() < 2_000);
		let text = "the quick brown fox jumps over the lazy dog; ".repeat(400);
		assert!(deflate(text.as_bytes(), Compression::Default).len() < 300);
		let screen = screenish(300, 200);
		let best = deflate(&screen, Compression::Best).len();
		let fast = deflate(&screen, Compression::Fast).len();
		assert!(best <= fast && best < screen.len() / 10, "best {best}, fast {fast}, of {}", screen.len());
		// Noise falls back to stored blocks: barely bigger than the input.
		let n = noise(200_000, 1);
		assert!(deflate(&n, Compression::Default).len() < n.len() + 100);
	}

	#[test]
	fn reads_a_hand_made_stored_block() {
		assert_eq!(inflate(&[0x01, 0x05, 0x00, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'], 100).unwrap(), b"hello");
	}

	/// The fault of a corrupt result.
	fn fault(r: Result<Vec<u8>>) -> Option<Fault> {
		match r {
			Err(Error::Corrupt { fault, .. }) => Some(fault),
			_ => None,
		}
	}

	#[test]
	fn rejects_bad_data() {
		let d = deflate(b"hello hello hello", Compression::Default);
		assert_eq!(inflate(&d[..d.len() - 1], 100), Err(Error::CutShort { len: d.len() - 1 }));
		assert_eq!(inflate(&[0x07], 100), Err(Error::corrupt(1, Fault::ReservedBlockType)));
		assert_eq!(fault(inflate(&[0x01, 0x05, 0x00, 0xFA, 0xFE], 100)), Some(Fault::StoredLengthCheck));
		assert_eq!(inflate(&[0x01, 0x05, 0x00, 0xFA, 0xFF, b'h'], 100), Err(Error::CutShort { len: 6 }));
		// Fixed block: a length-3 match (code 257, 7 bits 0000001) at distance 1 with no
		// bytes before it.
		assert_eq!(fault(inflate(&[0x03, 0x02, 0x00], 100)), Some(Fault::DistanceBeforeStart));
		assert_eq!(inflate(&[], 100), Err(Error::CutShort { len: 0 }));
	}

	/// A final fixed-code block holding these literal/length symbols, each followed by the
	/// distance symbol given, with no extra bits.
	fn fixed_block(syms: &[(usize, Option<usize>)]) -> Vec<u8> {
		let lit = canonical_codes(&fixed_lit_lengths());
		let dist = canonical_codes(&[FIXED_DISTANCE_LENGTH; 32]);
		let lens = fixed_lit_lengths();
		let mut w = BitWriter::default();
		w.bits(1, 1);
		w.bits(1, 2);
		for &(s, d) in syms {
			w.bits(lit[s].into(), lens[s].into());
			if let Some(d) = d {
				w.bits(dist[d].into(), FIXED_DISTANCE_LENGTH.into());
			}
		}
		w.bits(lit[END_OF_BLOCK].into(), lens[END_OF_BLOCK].into());
		w.finish()
	}

	#[test]
	fn refuses_symbols_that_never_occur() {
		let a = usize::from(b'a');
		assert_eq!(inflate(&fixed_block(&[(a, None), (257, Some(0))]), 100).as_deref(), Ok(&b"aaaa"[..]));
		assert_eq!(fault(inflate(&fixed_block(&[(286, None)]), 100)), Some(Fault::InvalidSymbol));
		assert_eq!(fault(inflate(&fixed_block(&[(287, None)]), 100)), Some(Fault::InvalidSymbol));
		assert_eq!(fault(inflate(&fixed_block(&[(a, None), (257, Some(30))]), 100)), Some(Fault::InvalidSymbol));
		assert_eq!(fault(inflate(&fixed_block(&[(a, None), (257, Some(31))]), 100)), Some(Fault::InvalidSymbol));
	}

	/// The start of a final dynamic block declaring `hlit` and `hdist` codes, with these
	/// code-length code lengths (in symbol order, 0 to 18).
	fn dynamic_start(hlit: u32, hdist: u32, cl_lens: &[u8; 19]) -> BitWriter {
		let mut w = BitWriter::default();
		w.bits(1, 1);
		w.bits(2, 2);
		w.bits(hlit - 257, 5);
		w.bits(hdist - 1, 5);
		w.bits(15, 4);
		for &s in &CL_ORDER {
			w.bits(cl_lens[s].into(), 3);
		}
		w
	}

	#[test]
	fn refuses_bad_dynamic_headers() {
		let mut w = BitWriter::default();
		w.bits(0b101, 3);
		w.bits(30, 5);
		w.bits(0, 9);
		assert_eq!(fault(inflate(&w.finish(), 100)), Some(Fault::TooManyCodes), "287 literal/length codes");
		let mut w = BitWriter::default();
		w.bits(0b101, 3);
		w.bits(0, 5);
		w.bits(30, 5);
		w.bits(0, 4);
		assert_eq!(fault(inflate(&w.finish(), 100)), Some(Fault::TooManyCodes), "31 distance codes");

		let mut cl = [0u8; 19];
		cl[..3].fill(1);
		assert_eq!(fault(inflate(&dynamic_start(257, 1, &cl).finish(), 100)), Some(Fault::OverSubscribedCode));
		let mut cl = [0u8; 19];
		cl[0] = 1;
		assert_eq!(fault(inflate(&dynamic_start(257, 1, &cl).finish(), 100)), Some(Fault::IncompleteCode));

		// Symbol 0 is the code 0 and symbol 16 (or 18) the code 1.
		let mut cl = [0u8; 19];
		cl[0] = 1;
		cl[16] = 1;
		let mut w = dynamic_start(257, 1, &cl);
		w.bits(1, 1);
		assert_eq!(fault(inflate(&w.finish(), 100)), Some(Fault::RepeatWithNoLength));
		let mut cl = [0u8; 19];
		cl[0] = 1;
		cl[18] = 1;
		let mut w = dynamic_start(257, 1, &cl);
		// 138 zeros twice: past the 258 lengths declared.
		w.bits(1, 1);
		w.bits(127, 7);
		w.bits(1, 1);
		w.bits(127, 7);
		assert_eq!(fault(inflate(&w.finish(), 100)), Some(Fault::LengthsOverrun));
		let mut w = dynamic_start(257, 1, &cl);
		// 138 and 120 zeros: every length 0, end-of-block's too.
		w.bits(1, 1);
		w.bits(127, 7);
		w.bits(1, 1);
		w.bits(109, 7);
		assert_eq!(fault(inflate(&w.finish(), 100)), Some(Fault::NoEndOfBlock));
	}

	#[test]
	fn refuses_a_distance_when_the_block_has_no_distance_code() {
		let mut lit = [0u8; 286];
		lit[usize::from(b'a')] = 1;
		lit[END_OF_BLOCK] = 2;
		lit[257] = 2;
		let dist = [0u8; 30];
		let header = DynamicHeader::new(&lit, &dist);
		let codes = canonical_codes(&lit);
		let send = |w: &mut BitWriter, s: usize| w.bits(codes[s].into(), lit[s].into());
		let mut w = BitWriter::default();
		w.bits(1, 1);
		w.bits(2, 2);
		header.write(&mut w);
		send(&mut w, usize::from(b'a'));
		send(&mut w, END_OF_BLOCK);
		assert_eq!(inflate(&w.finish(), 100).as_deref(), Ok(&b"a"[..]), "literals only are fine");
		let mut w = BitWriter::default();
		w.bits(1, 1);
		w.bits(2, 2);
		header.write(&mut w);
		send(&mut w, usize::from(b'a'));
		send(&mut w, 257);
		w.bits(0, 16);
		assert_eq!(fault(inflate(&w.finish(), 100)), Some(Fault::UnknownCode));
	}

	#[test]
	fn stops_at_the_limit() {
		let z = deflate(&vec![0; 1 << 20], Compression::Default);
		assert_eq!(inflate(&z, 1000), Err(Error::TooLarge { limit: 1000 }));
		assert_eq!(inflate(&z, 1 << 20).map(|v| v.len()), Ok(1 << 20));
		let s = deflate(&noise(5000, 9), Compression::Default);
		assert_eq!(inflate(&s, 4999), Err(Error::TooLarge { limit: 4999 }));
	}

	#[test]
	fn decodes_codes_longer_than_the_table() {
		// Byte k appears about 1.6^k times, so the rarest get codes of 15 bits, past what
		// the decoder's table holds; the noise keeps them literals.
		let mut data = Vec::new();
		let mut weight = 1.0f64;
		for byte in 0..24u8 {
			data.extend(std::iter::repeat_n(byte, weight as usize));
			weight *= 1.6;
		}
		let order = noise(data.len(), 11);
		let mut keyed: Vec<(u8, u8)> = order.into_iter().zip(data).collect();
		keyed.sort_unstable();
		let data: Vec<u8> = keyed.into_iter().map(|(_, b)| b).collect();
		let mut freq = [0u32; 286];
		for &b in &data {
			freq[b as usize] += 1;
		}
		assert!(code_lengths(&freq, 15).iter().any(|&l| u32::from(l) > crate::huffman::TABLE_BITS));
		let raw = deflate(&data, Compression::Fast);
		assert_eq!(inflate(&raw, data.len()).as_deref(), Ok(&data[..]));
		// Cut anywhere, it's an error and never a panic.
		for end in (0..raw.len()).step_by(97) {
			assert!(inflate(&raw[..end], data.len()).is_err());
		}
	}

	#[test]
	fn length_limited_codes() {
		// Fibonacci frequencies make the deepest possible Huffman tree.
		let mut fib = [1u32; 30];
		for i in 2..fib.len() {
			fib[i] = fib[i - 1] + fib[i - 2];
		}
		let lens = code_lengths(&fib, 15);
		assert!(lens.iter().all(|&l| (1..=15).contains(&l)));
		// Kraft: the code is complete.
		assert_eq!(lens.iter().map(|&l| 1u64 << (15 - l)).sum::<u64>(), 1 << 15);
		assert_eq!(code_lengths(&[0, 0, 5, 0], 7), [1, 0, 1, 0], "one used symbol gets a partner");
		assert_eq!(code_lengths(&[0, 0, 0], 7), [1, 1, 0]);
	}

	#[test]
	fn code_length_runs() {
		let lens = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 5];
		let runs = run_lengths(&lens);
		assert_eq!(runs, vec![(18, 1), (8, 0), (16, 3), (8, 0), (0, 0), (0, 0), (5, 0)]);
		let mut back = Vec::new();
		for &(s, e) in &runs {
			match s {
				16 => back.extend(std::iter::repeat_n(*back.last().unwrap(), 3 + e as usize)),
				17 => back.extend(std::iter::repeat_n(0, 3 + e as usize)),
				18 => back.extend(std::iter::repeat_n(0, 11 + e as usize)),
				v => back.push(v),
			}
		}
		assert_eq!(back, lens);
	}
}
