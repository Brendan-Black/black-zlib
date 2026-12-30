//! Raw deflate data (RFC 1951), the compression inside zlib, gzip, zip and PNG.
//!
//! [`deflate`] finds repeats with hash chains (and, at most levels, by deferring a match a byte to look for a longer one),
//! then writes each block whichever way is smallest: with Huffman
//! codes built for that block, with the fixed codes, or stored as is. [`inflate`] reads any
//! valid deflate data, up to a size limit the caller sets.

use crate::bits::BitWriter;

use crate::Result;
use crate::huffman::Shape;
use crate::inflate::inflate_into;

/// How hard [`deflate`] (and the zlib and gzip `compress` functions) look for repeats: a
/// level on the scale git's `core.compression` uses, or the default.
///
/// Level 0 stores the data uncompressed; 1 is the quickest and 9 the smallest. [`DEFAULT`]
/// (git's −1) compresses as one of 1 to 9, the one this crate thinks best.
///
/// [`DEFAULT`]: Level::DEFAULT
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Level(Choice);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Choice {
	#[default]
	Default,
	/// 0 to 9.
	Number(u8),
}

/// The level [`Level::DEFAULT`] compresses as: the knee of size against time over levels 1
/// to 9 in `src/benchmark.rs`.
const DEFAULT_NUMBER: u8 = 6;

impl Level {
	/// The default level.
	pub const DEFAULT: Level = Level(Choice::Default);

	/// The level git's config gives as `n`: −1 for the default, or 0 to 9. `None` for any
	/// other number, which isn't a level.
	pub const fn new(n: i64) -> Option<Level> {
		match n {
			-1 => Some(Level::DEFAULT),
			0..=9 => Some(Level(Choice::Number(n as u8))),
			_ => None,
		}
	}

	/// 0 to 9: the level this one compresses as; for [`DEFAULT`](Level::DEFAULT), the level
	/// this crate thinks best.
	pub const fn number(self) -> u8 {
		match self.0 {
			Choice::Default => DEFAULT_NUMBER,
			Choice::Number(n) => n,
		}
	}

	/// How this level searches for repeats; `None` for level 0, which stores the data.
	fn search(self) -> Option<Search> {
		match self.number() {
			0 => None,
			n => Some(LEVELS[usize::from(n) - 1]),
		}
	}

	/// A zlib header's FLEVEL, by RFC 1950's four meanings: 0 for the quickest levels (0 and
	/// 1), 1 for fast ones (2 to 5), 2 for the default and 6 to 8, 3 for the smallest (9).
	pub(crate) fn flevel(self) -> u8 {
		match self.0 {
			Choice::Default => 2,
			Choice::Number(0 | 1) => 0,
			Choice::Number(2..=5) => 1,
			Choice::Number(6..=8) => 2,
			Choice::Number(_) => 3,
		}
	}

	/// A gzip header's XFL, by RFC 1952's meanings: 4 for the quickest levels (0 and 1), 2
	/// for the smallest (9), 0 otherwise.
	pub(crate) fn xfl(self) -> u8 {
		match self.number() {
			0 | 1 => 4,
			9 => 2,
			_ => 0,
		}
	}
}

/// How the matcher searches at one level.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Search {
	/// The search depth: how many earlier positions with the same starting bytes are
	/// examined for each position.
	pub(crate) depth: usize,
	/// The defer limit: a match shorter than this is held back by one byte, in case the next
	/// position starts a longer one. `None` never defers.
	pub(crate) defer_limit: Option<usize>,
	/// The stop length: a match this long ends the search early.
	pub(crate) stop_length: usize,
	/// The index limit: the positions inside a match longer than this aren't added to the
	/// hash chains, so later data can't repeat from there.
	///
	/// What it buys, as `benchmark::index_limits` measured it over the corpus on 2026-12-30 at level 1 (at levels 2 to 4 alike):
	/// with 0, 4 and 8 the speed is about the same (within 3 %), and the output 1.054, 1.024 and 1.017 times that without a limit; then
	/// 16 is 3 % slower than 8 and none (258) is 7 % slower. So 8 has nearly all the speed there is to have, and levels 1 and 2,
	/// which are for speed, use it; the levels above give up the speed for the size.
	pub(crate) index_limit: usize,
}

/// Levels 1 to 9, as `src/benchmark.rs` chose them on 2026-12-13 (the README has its
/// results): for each level, of the settings no bigger than the level below's, the smallest
/// within the size target that beats the reference git's time at that level.
pub(crate) const LEVELS: [Search; 9] = {
	const ALL: usize = LONGEST_MATCH;
	const fn greedy(depth: usize, stop_length: usize, index_limit: usize) -> Search {
		Search { depth, defer_limit: None, stop_length, index_limit }
	}
	const fn deferring(depth: usize, defer_limit: usize, stop_length: usize) -> Search {
		Search { depth, defer_limit: Some(defer_limit), stop_length, index_limit: ALL }
	}
	[
		greedy(4, 16, 8),
		greedy(8, 16, 8),
		greedy(12, 16, ALL),
		greedy(16, 128, ALL),
		deferring(12, 16, 128),
		deferring(16, ALL, ALL),
		deferring(32, ALL, ALL),
		deferring(128, ALL, ALL),
		deferring(128, ALL, ALL),
	]
};

// ---------- the format's tables ----------

pub(crate) const LENGTH_FIRST: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
pub(crate) const LENGTH_EXTRA_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
pub(crate) const DISTANCE_FIRST: [u16; 30] =
	[1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
pub(crate) const DISTANCE_EXTRA_BITS: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
/// The order code-length code lengths are sent in.
pub(crate) const CODE_LENGTH_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

pub(crate) const END_OF_BLOCK: usize = 256;
const SHORTEST_MATCH: usize = 3;
pub(crate) const LONGEST_MATCH: usize = 258;
pub(crate) const MAX_DISTANCE: usize = 32768;
/// The most bytes one stored block holds: LEN is 16 bits.
const LONGEST_STORED: usize = 0xFFFF;

pub(crate) fn fixed_literal_lengths() -> [u8; 288] {
	let mut l = [8u8; 288];
	l[144..256].fill(9);
	l[256..280].fill(7);
	l
}

/// Every fixed distance code is 5 bits long.
pub(crate) const FIXED_DISTANCE_LENGTH: u8 = 5;
const FIXED_DISTANCE_LENGTHS: [u8; 30] = [FIXED_DISTANCE_LENGTH; 30];
/// Literal/length symbols that can occur (286 and 287 never do), and distance symbols (30
/// and 31 never do).
pub(crate) const LITERAL_SYMBOLS: usize = 286;
pub(crate) const DISTANCE_SYMBOLS: usize = 30;

// ---------- compression ----------

/// One LZ77 symbol: a literal byte (`dist == 0`) or a repeat of `len` bytes from `dist` back.
#[derive(Clone, Copy)]
struct Symbol {
	len: u16,
	dist: u16,
}

impl Symbol {
	fn literal(byte: u8) -> Symbol {
		Symbol { len: byte.into(), dist: 0 }
	}
}

/// Symbols per block. Each block gets its own Huffman codes, so smaller blocks adapt to
/// changing data, at the cost of more headers.
const BLOCK_SYMBOLS: usize = 1 << 15;

/// Compress `data` into raw deflate data, with no zlib wrapper.
pub fn deflate(data: &[u8], level: Level) -> Vec<u8> {
	match level.search() {
		None => {
			let mut w = BitWriter::default();
			write_stored(&mut w, data, true);
			w.finish()
		}
		Some(search) => deflate_with(data, search),
	}
}

/// Compress `data` by searching for repeats as `search` says.
pub(crate) fn deflate_with(data: &[u8], search: Search) -> Vec<u8> {
	let mut w = BitWriter::default();
	Searcher::new(search, data.len()).run(&mut w, data, Extent::End);
	w.finish()
}

/// Raw deflate data made a piece of input at a time. Fed in any pieces, it's byte for byte what
/// [`deflate`] makes of them together.
pub(crate) struct Deflater {
	method: Method,
	w: BitWriter,
	/// Input not yet compressed, after what repeats may still reach back to.
	kept: Vec<u8>,
}

enum Method {
	Store,
	Search {
		search: Search,
		/// Made once there's enough input to say how big its hash table would be for all of it.
		searcher: Option<Box<Searcher>>,
	},
}

/// How much input a [`Deflater`] takes in before compressing what it can.
const INPUT_PIECE: usize = 1 << 16;
/// How much input no longer needed a [`Deflater`] lets build up before moving the rest down.
const MOST_DEAD: usize = 4 * MAX_DISTANCE;

impl Deflater {
	/// A deflater whose output starts with `header`.
	pub(crate) fn new(level: Level, header: &[u8]) -> Deflater {
		let method = match level.search() {
			None => Method::Store,
			Some(search) => Method::Search { search, searcher: None },
		};
		let mut w = BitWriter::default();
		w.bytes(header);
		Deflater { method, w, kept: Vec::new() }
	}

	/// Take in `input`, appending to `out` whatever whole blocks are ready.
	pub(crate) fn feed(&mut self, input: &[u8], out: &mut Vec<u8>) {
		for piece in input.chunks(INPUT_PIECE) {
			self.kept.extend_from_slice(piece);
			self.compress_ready();
		}
		self.w.give(out);
	}

	/// Compress the input that doesn't depend on what follows it, and let go of what is done with.
	fn compress_ready(&mut self) {
		match &mut self.method {
			Method::Store => {
				// A full block is known not to be the last only once there's more.
				let blocks = self.kept.len().saturating_sub(1) / LONGEST_STORED;
				if blocks > 0 {
					let ready = blocks * LONGEST_STORED;
					write_stored(&mut self.w, &self.kept[..ready], false);
					self.kept.drain(..ready);
				}
			}
			Method::Search { search, searcher } => {
				let searcher = match searcher {
					Some(searcher) => searcher,
					// From here on the tables are as big as they get, whatever else comes.
					None if self.kept.len() >= 1 << (MAX_BUCKET_BITS - 1) => searcher.insert(Box::new(Searcher::new(*search, MAX_DISTANCE))),
					None => return,
				};
				searcher.run(&mut self.w, &self.kept, Extent::MoreToCome);
				let dead = searcher.windows_done();
				if dead * MAX_DISTANCE >= MOST_DEAD {
					searcher.let_go(dead);
					self.kept.drain(..dead * MAX_DISTANCE);
				}
			}
		}
	}

	/// End the input, appending the rest of the deflate data to `out`.
	pub(crate) fn finish(mut self, out: &mut Vec<u8>) {
		match self.method {
			Method::Store => write_stored(&mut self.w, &self.kept, true),
			Method::Search { search, searcher } => {
				let mut searcher = searcher.unwrap_or_else(|| Box::new(Searcher::new(search, self.kept.len())));
				searcher.run(&mut self.w, &self.kept, Extent::End);
			}
		}
		self.w.align();
		self.w.give(out);
	}
}

/// Whether the data given reaches the end of the input.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Extent {
	End,
	MoreToCome,
}

/// How many bytes from a position on settle what it's compressed as, whatever comes after them:
/// the byte itself, put out as a literal when the match is deferred; the longest match, from the
/// next byte on; and the bytes after the match that are hashed along with its last.
const SETTLING_BYTES: usize = 1 + LONGEST_MATCH + (SHORTEST_MATCH - 1);

/// Past this many bytes a block is never stored: its symbols with the fixed codes take at most
/// 9 bits for a literal, and for a repeat 8 + 5 (length) and 5 + 13 (distance).
const LONGEST_WORTH_STORING: usize = {
	const MOST_REPEAT_BITS: usize = 8 + 5 + 5 + 13;
	(3 + BLOCK_SYMBOLS * MOST_REPEAT_BITS + 7).div_ceil(8)
};

/// The search for repeats through the input, and the block being made of them. Positions count
/// from the start of the data [`run`](Self::run) is given.
struct Searcher {
	search: Search,
	matcher: Matcher,
	/// The block's symbols so far.
	syms: Vec<Symbol>,
	/// Where the block starts, or the part of it not let go.
	block_start: usize,
	/// How many of the block's bytes were let go.
	block_gone: usize,
	/// The next position to compress.
	at: usize,
	/// The match found at `at` one step early, while deciding whether to defer.
	found_ahead: Option<(usize, usize)>,
}

impl Searcher {
	/// A searcher for `len` bytes of input.
	fn new(search: Search, len: usize) -> Searcher {
		let syms = Vec::with_capacity(BLOCK_SYMBOLS.min(len + 1));
		Searcher { search, matcher: Matcher::new(len, search), syms, block_start: 0, block_gone: 0, at: 0, found_ahead: None }
	}

	/// How many whole windows at the start of the data nothing reads again: repeats can't reach
	/// back to them, and the current block doesn't start there or is too long to be stored.
	fn windows_done(&self) -> usize {
		let reach = self.at.saturating_sub(MAX_DISTANCE);
		let block_len = self.block_gone + self.at - self.block_start;
		let done = if block_len > LONGEST_WORTH_STORING { reach } else { reach.min(self.block_start) };
		done / MAX_DISTANCE
	}

	/// Move every position down by `windows` whole windows, whose bytes the data starts without
	/// from now on.
	fn let_go(&mut self, windows: usize) {
		let gone = windows * MAX_DISTANCE;
		self.matcher.let_go(gone);
		self.at -= gone;
		self.block_gone += gone.saturating_sub(self.block_start);
		self.block_start = self.block_start.saturating_sub(gone);
	}

	/// Compress `data` from where the last call stopped: to its end when that's the input's, else
	/// as far as bytes yet to come can't change.
	fn run(&mut self, w: &mut BitWriter, data: &[u8], extent: Extent) {
		let stop = if extent == Extent::End { data.len() } else { (data.len() + 1).saturating_sub(SETTLING_BYTES) };
		let m = &mut self.matcher;
		let mut i = self.at;
		while i < stop {
			let (len, dist) = self.found_ahead.take().unwrap_or_else(|| m.find(data, i));
			m.insert(data, i);
			if len < SHORTEST_MATCH {
				self.syms.push(Symbol::literal(data[i]));
				i += 1;
			} else {
				// Deferring: if the next position starts a longer match, take this byte as a
				// literal instead.
				let ahead = if self.search.defer_limit.is_some_and(|limit| len < limit) { Some(m.find(data, i + 1)) } else { None };
				if let Some(ahead) = ahead.filter(|a| a.0 > len) {
					self.syms.push(Symbol::literal(data[i]));
					i += 1;
					self.found_ahead = Some(ahead);
				} else {
					self.syms.push(Symbol { len: len as u16, dist: dist as u16 });
					if len <= self.search.index_limit {
						for k in i + 1..i + len {
							m.insert(data, k);
						}
					}
					i += len;
				}
			}
			if self.syms.len() >= BLOCK_SYMBOLS {
				write_block(w, &self.syms, Raw { gone: self.block_gone, kept: &data[self.block_start..i] }, i == data.len());
				self.syms.clear();
				(self.block_start, self.block_gone) = (i, 0);
			}
		}
		self.at = i;
		if extent == Extent::End && (!self.syms.is_empty() || data.is_empty()) {
			write_block(w, &self.syms, Raw { gone: self.block_gone, kept: &data[self.block_start..] }, true);
		}
	}
}

/// The input bytes of a block.
#[derive(Clone, Copy)]
struct Raw<'a> {
	/// How many were let go, once there were too many to be worth storing.
	gone: usize,
	/// Those after them.
	kept: &'a [u8],
}

/// The hash table's size, as a power of two: big enough that positions rarely share a
/// bucket by chance, and no bigger than the input needs.
const MAX_BUCKET_BITS: u32 = 15;
const MIN_BUCKET_BITS: u32 = 8;

/// Finds earlier occurrences of the bytes at a position, through chains of positions that
/// share a hash of their first three bytes. Positions are stored plus one, so that 0 (the
/// value a new table starts with) means none.
struct Matcher {
	/// By hash: the latest position with it.
	latest: Vec<usize>,
	/// By position modulo the window: the position before it with the same hash.
	earlier: Vec<usize>,
	bucket_bits: u32,
	search: Search,
}

impl Matcher {
	/// A matcher for `len` bytes of input.
	fn new(len: usize, search: Search) -> Self {
		let bucket_bits = (usize::BITS - len.leading_zeros()).clamp(MIN_BUCKET_BITS, MAX_BUCKET_BITS);
		let window = MAX_DISTANCE.min(len.next_power_of_two());
		Matcher { latest: vec![0; 1 << bucket_bits], earlier: vec![0; window], bucket_bits, search }
	}

	/// Move every position down by `gone`, a whole number of windows, so that each keeps its slot.
	/// Those that go below the start become none: they are out of reach.
	fn let_go(&mut self, gone: usize) {
		debug_assert_eq!(gone % self.earlier.len(), 0);
		for position in self.latest.iter_mut().chain(&mut self.earlier) {
			*position = position.saturating_sub(gone);
		}
	}

	fn hash(&self, d: &[u8], i: usize) -> usize {
		let v = (d[i] as u32) << 16 | (d[i + 1] as u32) << 8 | d[i + 2] as u32;
		(v.wrapping_mul(0x9E37_79B1) >> (32 - self.bucket_bits)) as usize
	}

	fn insert(&mut self, d: &[u8], i: usize) {
		if i + SHORTEST_MATCH <= d.len() {
			let h = self.hash(d, i);
			let slot = i & (self.earlier.len() - 1);
			self.earlier[slot] = self.latest[h];
			self.latest[h] = i + 1;
		}
	}

	/// The longest earlier match for the bytes at `i` as (length, distance), or length 0.
	fn find(&self, d: &[u8], i: usize) -> (usize, usize) {
		if i + SHORTEST_MATCH > d.len() {
			return (0, 0);
		}
		let max_len = LONGEST_MATCH.min(d.len() - i);
		let stop = self.search.stop_length.min(max_len);
		let (mut best_len, mut best_dist) = (0, 0);
		let mut next = self.latest[self.hash(d, i)];
		let mut tries = self.search.depth;
		while next != 0 && tries > 0 {
			let cand = next - 1;
			if cand >= i || i - cand > MAX_DISTANCE {
				break;
			}
			tries -= 1;
			// Only a candidate that beats the best so far is worth comparing in full.
			let probe = best_len.min(max_len - 1);
			if d[cand + probe] == d[i + probe] {
				let len = common_length(&d[cand..], &d[i..], max_len);
				if len > best_len {
					(best_len, best_dist) = (len, i - cand);
					if len >= stop {
						break;
					}
				}
			}
			next = self.earlier[cand & (self.earlier.len() - 1)];
			// A slot overwritten by a newer position ends the chain.
			if next > cand {
				break;
			}
		}
		if best_len >= SHORTEST_MATCH { (best_len, best_dist) } else { (0, 0) }
	}
}

/// How many of the first `max` bytes of `a` and `b` are the same, compared a word at a time.
#[inline]
fn common_length(a: &[u8], b: &[u8], max: usize) -> usize {
	let mut n = 0;
	while n + 8 <= max {
		let x = u64::from_le_bytes(a[n..n + 8].try_into().expect("8 bytes")) ^ u64::from_le_bytes(b[n..n + 8].try_into().expect("8 bytes"));
		if x != 0 {
			return n + (x.trailing_zeros() / 8) as usize;
		}
		n += 8;
	}
	while n < max && a[n] == b[n] {
		n += 1;
	}
	n
}

/// Each match length's length code, less 257.
static LENGTH_CODES: [u8; LONGEST_MATCH + 1] = {
	let mut t = [0u8; LONGEST_MATCH + 1];
	let mut code = 0;
	while code < LENGTH_FIRST.len() {
		let end = if code + 1 < LENGTH_FIRST.len() { LENGTH_FIRST[code + 1] as usize } else { LONGEST_MATCH + 1 };
		let mut len = LENGTH_FIRST[code] as usize;
		while len < end {
			t[len] = code as u8;
			len += 1;
		}
		code += 1;
	}
	t
};

fn len_code(len: usize) -> usize {
	LENGTH_CODES[len] as usize
}

/// The distance code of `dist`. By the table of RFC 1951 3.2.5, counting distances from 0, every run of distances that have the same
/// highest bit is halved between two codes: the number of that bit says which pair, and the bit below it which of the two. Distances
/// 0 and 1 have no bit below, and are codes 0 and 1.
fn dist_code(dist: usize) -> usize {
	let from_zero = dist as u32 - 1;
	match from_zero.checked_ilog2() {
		None | Some(0) => from_zero as usize,
		Some(highest) => (2 * highest + (from_zero >> (highest - 1) & 1)) as usize,
	}
}

/// Write one block of `syms`, which encode the input bytes `raw`, whichever way is smallest.
fn write_block(w: &mut BitWriter, syms: &[Symbol], raw: Raw, last: bool) {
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
	let fixed_lit = fixed_literal_lengths();
	let fixed_bits = 3 + data_bits(syms, &fixed_lit, &FIXED_DISTANCE_LENGTHS);
	// Each stored chunk: 3 header bits, up to 7 bits of padding, LEN and NLEN, the bytes.
	let raw_len = raw.gone + raw.kept.len();
	let stored_bits = raw_len.div_ceil(LONGEST_STORED).max(1) * (3 + 7 + 32) + raw_len * 8;

	if stored_bits < dynamic_bits.min(fixed_bits) {
		assert_eq!(raw.gone, 0, "a block too long to store is never smallest stored");
		write_stored(w, raw.kept, last);
	} else if fixed_bits <= dynamic_bits {
		w.bits(last as u32, 1);
		w.bits(1, 2);
		write_data(w, syms, &fixed_lit, &FIXED_DISTANCE_LENGTHS);
	} else {
		w.bits(last as u32, 1);
		w.bits(2, 2);
		header.write(w);
		write_data(w, syms, &lit_lens, &dist_lens);
	}
}

/// Write `raw` as stored blocks of up to [`LONGEST_STORED`] bytes each (one empty block if it's empty).
fn write_stored(w: &mut BitWriter, raw: &[u8], last: bool) {
	let chunks: Vec<&[u8]> = if raw.is_empty() { vec![raw] } else { raw.chunks(LONGEST_STORED).collect() };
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
			bits += (lit_lens[257 + lc] + LENGTH_EXTRA_BITS[lc] + dist_lens[dc] + DISTANCE_EXTRA_BITS[dc]) as usize;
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
			w.bits((s.len - LENGTH_FIRST[lc]) as u32, LENGTH_EXTRA_BITS[lc] as u32);
			let dc = dist_code(s.dist as usize);
			w.bits(dist_codes[dc] as u32, dist_lens[dc] as u32);
			w.bits((s.dist - DISTANCE_FIRST[dc]) as u32, DISTANCE_EXTRA_BITS[dc] as u32);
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
		let hclen = CODE_LENGTH_ORDER.iter().rposition(|&s| cl_lens[s] != 0).map_or(4, |p| (p + 1).max(4));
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
		for &s in &CODE_LENGTH_ORDER[..self.hclen] {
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

/// The default and every numbered level, for tests to loop over.
#[cfg(test)]
pub(crate) fn every_level() -> Vec<Level> {
	let mut levels = vec![Level::DEFAULT];
	levels.extend((0..=9).map(|n| Level::new(n).expect("0 to 9 are levels")));
	levels
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::error::{Error, Fault};

	#[test]
	fn each_distance_has_the_code_whose_distances_hold_it() {
		for (code, (&first, &extra)) in DISTANCE_FIRST.iter().zip(&DISTANCE_EXTRA_BITS).enumerate() {
			let first = usize::from(first);
			for dist in first..first + (1 << extra) {
				assert_eq!(dist_code(dist), code, "{dist}");
			}
		}
		assert_eq!(dist_code(MAX_DISTANCE), DISTANCE_FIRST.len() - 1);
	}

	#[test]
	fn level_zero_stores() {
		let data = noise(200_000, 5);
		let raw = deflate(&data, Level::new(0).unwrap());
		// Four stored blocks, 5 header bytes each.
		assert_eq!(raw.len(), data.len() + 4 * 5);
		assert_eq!(inflate(&raw, data.len()).unwrap(), data);
		assert_eq!(deflate(b"", Level::new(0).unwrap()), [0x01, 0x00, 0x00, 0xFF, 0xFF]);
		// Even repeats aren't searched for.
		assert_eq!(deflate(&[7; 1000], Level::new(0).unwrap()).len(), 1005);
	}

	#[test]
	fn higher_levels_are_no_bigger() {
		let text: Vec<u8> = (0..3000u32).flat_map(|i| format!("line {} of {}; ", i % 97, i % 13).into_bytes()).collect();
		for data in [screenish(300, 200), text] {
			let sizes: Vec<usize> = (1..=9).map(|n| deflate(&data, Level::new(n).unwrap()).len()).collect();
			// Allow a little noise between neighbouring levels, but the ends must be ordered.
			assert!(sizes[8] <= sizes[0], "level sizes {sizes:?}");
			assert!(sizes[8] < data.len() / 4, "level sizes {sizes:?} of {}", data.len());
		}
		assert_eq!((Level::new(-2), Level::new(10), Level::new(-1)), (None, None, Some(Level::DEFAULT)));
	}

	#[test]
	fn every_level_shrinks_long_runs() {
		let spaces = vec![b' '; 2_000_000];
		for n in 1..=9 {
			let raw = deflate(&spaces, Level::new(n).unwrap());
			assert!(raw.len() < 100_000, "level {n}: {} bytes", raw.len());
			assert_eq!(inflate(&raw, spaces.len()).as_deref(), Ok(&spaces[..]), "level {n}");
		}
	}

	#[test]
	fn hostile_input_is_bounded_by_the_search_depth() {
		// Two bytes alternating, broken every so often: every position's chain is long, and
		// most candidates fail after a few bytes.
		let mut data = Vec::with_capacity(1 << 20);
		let mut r = 99u64;
		while data.len() < 1 << 20 {
			r ^= r << 13;
			r ^= r >> 7;
			r ^= r << 17;
			data.extend(std::iter::repeat_n(*b"ab", 1 + (r % 40) as usize).flatten());
			data.push(b'c');
		}
		for level in every_level() {
			let raw = deflate(&data, level);
			assert_eq!(inflate(&raw, data.len()).as_deref(), Ok(&data[..]), "{level:?}");
		}
	}

	#[test]
	fn a_deflater_keeps_only_what_it_still_needs() {
		// Noise is stored, so its blocks are kept whole; a run's block is let go as it grows.
		for data in [noise(3_000_000, 41), vec![0; 3_000_000]] {
			for level in every_level() {
				let mut deflater = Deflater::new(level, &[]);
				let mut out = Vec::new();
				for piece in data.chunks(10_000) {
					deflater.feed(piece, &mut out);
					assert!(deflater.kept.len() <= MAX_DISTANCE + LONGEST_WORTH_STORING + MOST_DEAD + INPUT_PIECE, "{level:?}: {}", deflater.kept.len());
				}
				deflater.finish(&mut out);
				assert_eq!(inflate(&out, data.len()).as_deref(), Ok(&data[..]), "{level:?}");
			}
		}
	}

	#[test]
	fn counts_what_it_used() {
		let mut d = deflate(b"hello hello hello", Level::DEFAULT);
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
			// Around a stored block's limit and the window's.
			("65,535 noise", noise(65_535, 20)),
			("65,536 noise", noise(65_536, 21)),
			("32,768 repeating", (0..32_768u32).map(|i| (i % 251) as u8).collect()),
			("32,769 repeating", (0..32_769u32).map(|i| (i % 251) as u8).collect()),
			// A repeat at the greatest distance, and matches of the greatest length.
			("far repeat", [noise(32_768, 22), noise(300, 22)].concat()),
			("long matches", [b"x".repeat(10), noise(258, 23), noise(258, 23), noise(258, 23)].concat()),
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
		assert!(deflate(&vec![0; 1 << 20], Level::DEFAULT).len() < 2_000);
		let text = "the quick brown fox jumps over the lazy dog; ".repeat(400);
		assert!(deflate(text.as_bytes(), Level::DEFAULT).len() < 300);
		let screen = screenish(300, 200);
		let best = deflate(&screen, Level::new(9).unwrap()).len();
		let fast = deflate(&screen, Level::new(1).unwrap()).len();
		assert!(best <= fast && best < screen.len() / 10, "best {best}, fast {fast}, of {}", screen.len());
		// Noise falls back to stored blocks: barely bigger than the input.
		let n = noise(200_000, 1);
		assert!(deflate(&n, Level::DEFAULT).len() < n.len() + 100);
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
		let d = deflate(b"hello hello hello", Level::DEFAULT);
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
		let lit = canonical_codes(&fixed_literal_lengths());
		let dist = canonical_codes(&[FIXED_DISTANCE_LENGTH; 32]);
		let lens = fixed_literal_lengths();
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
		for &s in &CODE_LENGTH_ORDER {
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
		let z = deflate(&vec![0; 1 << 20], Level::DEFAULT);
		assert_eq!(inflate(&z, 1000), Err(Error::TooLarge { limit: 1000 }));
		assert_eq!(inflate(&z, 1 << 20).map(|v| v.len()), Ok(1 << 20));
		let s = deflate(&noise(5000, 9), Level::DEFAULT);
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
		assert!(code_lengths(&freq, 15).iter().any(|&l| u32::from(l) > crate::huffman::LiteralDecoder::TABLE_BITS));
		let raw = deflate(&data, Level::new(1).unwrap());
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
