//! Canonical Huffman codes (RFC 1951 §3.2.2): built from code lengths, checked for
//! completeness, and decoded.
//!
//! The decoder has two paths built from the same counts and first codes. Short codes are found
//! by one lookup, in a table indexed by the next input bits. Codes too long for the table are
//! found by comparing the next 15 bits, taken most significant first and so left-justified, with
//! each length's limit: the code's length is the first whose limit is above them (Moffat and
//! Turpin, "On the implementation of minimum redundancy prefix codes", 1997).

use crate::bits::BitReader;
use crate::deflate::{DISTANCE_EXTRA_BITS, DISTANCE_FIRST, DISTANCE_SYMBOLS, END_OF_BLOCK, LENGTH_EXTRA_BITS, LENGTH_FIRST, LITERAL_SYMBOLS};
use crate::error::Fault;
use crate::{Error, Result};

/// The longest code deflate allows.
pub(crate) const MAX_BITS: u32 = 15;
/// The sum of 2^(15 − length) over a complete code's lengths.
const COMPLETE: u32 = 1 << MAX_BITS;

/// A canonical code's shape: how many codes have each length, and each length's first code.
pub(crate) struct Shape {
	/// Those of length 0, unused, aren't all counted.
	count: [u32; 16],
	first: [u32; 16],
}

impl Shape {
	pub(crate) fn new(lens: &[u8]) -> Shape {
		let mut count = [0u32; 16];
		for (_, group) in used_groups(lens) {
			for &l in group {
				count[usize::from(l)] += 1;
			}
		}
		// The first code of length 1 is 0; each longer length's is the one before's first
		// code plus its count, doubled.
		let mut first = [0u32; 16];
		for l in 2..16 {
			first[l] = (first[l - 1] + count[l - 1]) << 1;
		}
		Shape { count, first }
	}

	/// The sum of 2^(15 − L) over every used code length L: [`COMPLETE`] for a complete code,
	/// more for an over-subscribed one.
	fn kraft_sum(&self) -> u32 {
		(1..16).map(|l| self.count[l] << (MAX_BITS as usize - l)).sum()
	}

	fn used(&self) -> u32 {
		self.count[1..].iter().sum()
	}

	/// Each symbol's code, bit-reversed so the lowest bit is the code's first, as a writer
	/// packing from the lowest bit sends it; 0 for unused symbols.
	pub(crate) fn reversed_codes(&self, lens: &[u8]) -> Vec<u16> {
		let mut next = self.first;
		lens
			.iter()
			.map(|&l| {
				if l == 0 {
					return 0;
				}
				let code = next[l as usize];
				next[l as usize] += 1;
				reverse(code, l.into())
			})
			.collect()
	}
}

/// The code lengths in groups of eight, each with its first symbol, without the groups that are
/// all unused: most are, in the codes of a short text.
fn used_groups(lens: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
	const GROUP: usize = 8;
	lens.chunks(GROUP).enumerate().filter(|(_, group)| **group != [0; GROUP]).map(|(i, group)| (i * GROUP, group))
}

/// The low `len` bits of `code`, in the opposite order.
fn reverse(code: u32, len: u32) -> u16 {
	(code as u16).reverse_bits() >> (16 - len)
}

/// Which of deflate's codes a set of lengths is, which decides what its symbols mean and the
/// incomplete codes allowed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeKind {
	/// The code-length code of a dynamic block: always complete.
	CodeLengths,
	/// Literal/length codes: complete, or one code of length 1.
	Literals,
	/// Distance codes: complete, one code of length 1, or no codes at all.
	Distances,
}

/// What the input's next code stands for and how long it is, in one word so that a lookup gives
/// all of it. From the lowest bit up: 5 bits for the length of the code and its extra bits
/// together, 3 unused, 4 for the code's length, 4 for what kind of symbol it is (none of them set
/// where there is no such code), and 16 for the symbol's value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Entry(u32);

impl Entry {
	/// No code starts with these bits.
	pub(crate) const NONE: Entry = Entry(0);
	const LITERAL: u32 = 1 << 12;
	const REPEAT: u32 = 1 << 13;
	const END: u32 = 1 << 14;
	const NEVER: u32 = 1 << 15;
	/// One bit more, in the code alone and with its extra bits.
	const CODE_BIT: u32 = 1 << 8 | 1;

	const fn new(kind: u32, value: u16, extra_bits: u8) -> Entry {
		Entry((value as u32) << 16 | kind | extra_bits as u32)
	}

	/// What each symbol of a code of this kind stands for, its code's length not yet in it.
	fn meanings(kind: CodeKind) -> &'static [Entry] {
		static CODE_LENGTHS: [Entry; 19] = {
			let mut all = [Entry::NONE; 19];
			let mut symbol = 0;
			while symbol < all.len() {
				all[symbol] = Entry::new(Entry::LITERAL, symbol as u16, 0);
				symbol += 1;
			}
			all
		};
		static LITERALS: [Entry; 288] = {
			let mut all = [Entry::new(Entry::NEVER, 0, 0); 288];
			let mut symbol = 0;
			while symbol < LITERAL_SYMBOLS {
				all[symbol] = if symbol < END_OF_BLOCK {
					Entry::new(Entry::LITERAL, symbol as u16, 0)
				} else if symbol == END_OF_BLOCK {
					Entry::new(Entry::END, 0, 0)
				} else {
					let i = symbol - END_OF_BLOCK - 1;
					Entry::new(Entry::REPEAT, LENGTH_FIRST[i], LENGTH_EXTRA_BITS[i])
				};
				symbol += 1;
			}
			all
		};
		static DISTANCES: [Entry; 32] = {
			let mut all = [Entry::new(Entry::NEVER, 0, 0); 32];
			let mut symbol = 0;
			while symbol < DISTANCE_SYMBOLS {
				all[symbol] = Entry::new(Entry::REPEAT, DISTANCE_FIRST[symbol], DISTANCE_EXTRA_BITS[symbol]);
				symbol += 1;
			}
			all
		};
		match kind {
			CodeKind::CodeLengths => &CODE_LENGTHS,
			CodeKind::Literals => &LITERALS,
			CodeKind::Distances => &DISTANCES,
		}
	}

	/// The same symbol, with a code of `len` bits.
	fn coded(self, len: u32) -> Entry {
		Entry(self.0 + len * Entry::CODE_BIT)
	}

	/// A byte of output, or a code-length symbol: [`value`](Self::value) is it.
	#[inline(always)]
	pub(crate) fn is_literal(self) -> bool {
		self.0 & Entry::LITERAL != 0
	}

	/// A repeat's length or distance: [`value_with_extra`](Self::value_with_extra) is it.
	#[inline(always)]
	pub(crate) fn is_repeat(self) -> bool {
		self.0 & Entry::REPEAT != 0
	}

	pub(crate) fn is_end_of_block(self) -> bool {
		self.0 & Entry::END != 0
	}

	#[inline(always)]
	pub(crate) fn value(self) -> usize {
		(self.0 >> 16) as usize
	}

	/// The length of the code.
	#[inline(always)]
	pub(crate) fn code_bits(self) -> u32 {
		self.0 >> 8 & 15
	}

	/// How many extra bits follow the code.
	pub(crate) fn extra_bits(self) -> u32 {
		self.all_bits() - self.code_bits()
	}

	/// The length of the code and its extra bits.
	#[inline(always)]
	pub(crate) fn all_bits(self) -> u32 {
		self.0 & 31
	}

	/// The value, with the extra bits that follow the code in `bits`, the input from the code on.
	#[inline(always)]
	pub(crate) fn value_with_extra(self, bits: u64) -> usize {
		self.value() + ((bits & ((1 << self.all_bits()) - 1)) >> self.code_bits()) as usize
	}
}

/// A code ready for decoding, of at most `SYMBOLS` symbols, with a table of at most `PLACES`
/// places, a power of two. It may be [`read`](Self::read) into again and again.
#[derive(Clone)]
pub(crate) struct Decoder<const PLACES: usize, const SYMBOLS: usize> {
	/// By the next input bits, as many as `mask` has: the code they start with, if it's no longer
	/// than that. Places past `mask` hold nothing of use.
	table: [Entry; PLACES],
	mask: usize,
	kind: CodeKind,
	/// By length L: (first code of L + count of L) << (15 − L). The limits never fall as L
	/// rises, so the first L whose limit is above a left-justified code is its length.
	limit: [u32; 16],
	first: [u32; 16],
	/// By length L: where L's symbols start in `sorted`.
	start: [u32; 16],
	/// The used symbols in code order: by length, then by symbol.
	sorted: [u16; SYMBOLS],
}

/// The decoder of a dynamic block's code-length code: all of its codes, at most 7 bits long, are
/// in the table.
pub(crate) type LengthsDecoder = Decoder<128, 19>;
pub(crate) type LiteralDecoder = Decoder<1024, 288>;
pub(crate) type DistanceDecoder = Decoder<256, 32>;

impl<const PLACES: usize, const SYMBOLS: usize> Decoder<PLACES, SYMBOLS> {
	/// The most bits the table is indexed by; codes longer than this take the long path.
	pub(crate) const TABLE_BITS: u32 = {
		assert!(PLACES.is_power_of_two());
		PLACES.ilog2()
	};

	/// A decoder with no code in it yet.
	pub(crate) const fn empty(kind: CodeKind) -> Self {
		Decoder { table: [Entry::NONE; PLACES], mask: 0, kind, limit: [0; 16], first: [0; 16], start: [0; 16], sorted: [0; SYMBOLS] }
	}

	/// Become the decoder of the code with these lengths, refusing over-subscribed codes and the
	/// incomplete codes this kind doesn't allow.
	pub(crate) fn read(&mut self, lens: &[u8]) -> std::result::Result<(), Fault> {
		let shape = Shape::new(lens);
		let sum = shape.kraft_sum();
		if sum > COMPLETE {
			return Err(Fault::OverSubscribedCode);
		}
		if sum < COMPLETE {
			let allowed = match self.kind {
				CodeKind::CodeLengths => false,
				CodeKind::Literals => shape.used() == 1 && shape.count[1] == 1,
				CodeKind::Distances => shape.used() == 0 || shape.used() == 1 && shape.count[1] == 1,
			};
			if !allowed {
				return Err(Fault::IncompleteCode);
			}
		}
		let Shape { count, first } = shape;
		let mut longest = 1;
		for l in 1..16 {
			self.limit[l] = (first[l] + count[l]) << (MAX_BITS as usize - l);
			if l < 15 {
				self.start[l + 1] = self.start[l] + count[l];
			}
			if count[l] != 0 {
				longest = l as u32;
			}
		}
		self.first = first;
		// The unused symbols met go after all the used ones, out of the way.
		let mut place = self.start;
		place[0] = self.start[15] + count[15];
		for (first_symbol, group) in used_groups(lens) {
			for (symbol, &l) in (first_symbol..).zip(group) {
				let place = &mut place[usize::from(l)];
				self.sorted[*place as usize] = symbol as u16;
				*place += 1;
			}
		}
		let table_bits = longest.min(Self::TABLE_BITS);
		self.mask = (1 << table_bits) - 1;
		// A place is the input's next bits, the first of them lowest. So a table by one bit more
		// is the table so far, twice over, and then the codes of that length, a place each.
		let meanings = Entry::meanings(self.kind);
		self.table[0] = Entry::NONE;
		for l in 1..=table_bits {
			let half = 1 << (l - 1);
			let (so_far, again) = self.table.split_at_mut(half);
			again[..half].copy_from_slice(so_far);
			let (start, count) = (self.start[l as usize] as usize, count[l as usize] as usize);
			for (code, &symbol) in (first[l as usize]..).zip(&self.sorted[start..start + count]) {
				self.table[usize::from(reverse(code, l))] = meanings[usize::from(symbol)].coded(l);
			}
		}
		Ok(())
	}

	/// The code that `bits`, the input's next, start with; [`Entry::NONE`] when there is none.
	#[inline(always)]
	pub(crate) fn find(&self, bits: u64) -> Entry {
		let entry = self.table[bits as usize & self.mask & (PLACES - 1)];
		if entry != Entry::NONE { entry } else { self.find_long(bits) }
	}

	/// Like [`find`](Self::find) for a code the table doesn't hold, by comparing the next 15 bits
	/// with each length's limit.
	#[cold]
	fn find_long(&self, bits: u64) -> Entry {
		// The next 15 bits in code order, most significant first.
		let x = u32::from(reverse(bits as u32 & (COMPLETE - 1), MAX_BITS));
		for l in 1..16 {
			if x < self.limit[l] {
				let index = self.start[l] + (x >> (MAX_BITS as usize - l)) - self.first[l];
				return Entry::meanings(self.kind)[usize::from(self.sorted[index as usize])].coded(l as u32);
			}
		}
		Entry::NONE
	}

	/// Read the next code, but not the extra bits that follow it.
	#[inline]
	pub(crate) fn decode(&self, r: &mut BitReader) -> Result<Entry> {
		r.fill(MAX_BITS);
		let entry = self.find(r.buf);
		if entry != Entry::NONE {
			r.consume(entry.code_bits())?;
			return Ok(entry);
		}
		// Bits past the end of the input read as zeros; others might have made a code.
		if r.n < MAX_BITS {
			return Err(r.cut_short());
		}
		let offset = r.used();
		// The bits it took to tell count as read, wherever the input was cut into pieces.
		r.consume(MAX_BITS)?;
		Err(Error::corrupt(offset, Fault::UnknownCode))
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::bits::BitWriter;

	/// A decoder with a table of `PLACES` places for the code with these lengths.
	fn read<const PLACES: usize>(lens: &[u8], kind: CodeKind) -> std::result::Result<Decoder<PLACES, 288>, Fault> {
		let mut decoder = Decoder::empty(kind);
		decoder.read(lens).map(|()| decoder)
	}

	/// Each used symbol's code as a string of bits, first bit first.
	fn code_strings(lens: &[u8]) -> Vec<String> {
		let shape = Shape::new(lens);
		let codes = shape.reversed_codes(lens);
		lens.iter().zip(codes).map(|(&l, c)| (0..l).map(|b| if c >> b & 1 == 1 { '1' } else { '0' }).collect()).collect()
	}

	#[test]
	fn the_rfcs_example() {
		// RFC 1951 §3.2.2: lengths (3, 3, 3, 3, 3, 2, 4, 4) for A to H.
		let codes = code_strings(&[3, 3, 3, 3, 3, 2, 4, 4]);
		assert_eq!(codes, ["010", "011", "100", "101", "110", "00", "1110", "1111"]);
	}

	#[test]
	fn the_fixed_code() {
		// RFC 1951 §3.2.6.
		let mut lens = [8u8; 288];
		lens[144..256].fill(9);
		lens[256..280].fill(7);
		let codes = code_strings(&lens);
		let n = |s: &str| u32::from_str_radix(s, 2).unwrap();
		for (sym, code) in codes.iter().enumerate() {
			let (first, bits) = match sym {
				0..=143 => (0b0011_0000 + sym, 8),
				144..=255 => (0b1_1001_0000 + sym - 144, 9),
				256..=279 => (sym - 256, 7),
				_ => (0b1100_0000 + sym - 280, 8),
			};
			assert_eq!((n(code), code.len()), (first as u32, bits), "symbol {sym}");
		}
		assert_eq!(codes[143], "10111111");
		assert_eq!(codes[255], "111111111");
		assert_eq!(codes[279], "0010111");
		assert_eq!(codes[287], "11000111");
		assert!(read::<1024>(&lens, CodeKind::Literals).is_ok());
		assert!(read::<256>(&[5; 32], CodeKind::Distances).is_ok(), "the fixed distance code is complete");
	}

	#[test]
	fn completeness() {
		let check = |lens: &[u8], kind| read::<128>(lens, kind).err();
		use CodeKind::*;
		assert_eq!(check(&[1, 1, 1], Literals), Some(Fault::OverSubscribedCode));
		assert_eq!(check(&[2, 2, 2, 2, 2], Distances), Some(Fault::OverSubscribedCode));
		assert_eq!(check(&[1, 2, 2], CodeLengths), None, "complete");
		assert_eq!(check(&[3, 3, 3, 3, 3, 2, 4, 4], CodeLengths), None, "complete");
		assert_eq!(check(&[1, 2, 0], CodeLengths), Some(Fault::IncompleteCode));
		assert_eq!(check(&[1, 2, 0], Literals), Some(Fault::IncompleteCode));
		assert_eq!(check(&[1, 2, 0], Distances), Some(Fault::IncompleteCode));
		// One code of length 1.
		assert_eq!(check(&[0, 1, 0], CodeLengths), Some(Fault::IncompleteCode));
		assert_eq!(check(&[0, 1, 0], Literals), None);
		assert_eq!(check(&[0, 1, 0], Distances), None);
		// One code, but longer.
		assert_eq!(check(&[0, 2, 0], Distances), Some(Fault::IncompleteCode));
		// No codes.
		assert_eq!(check(&[0, 0, 0], CodeLengths), Some(Fault::IncompleteCode));
		assert_eq!(check(&[0, 0, 0], Literals), Some(Fault::IncompleteCode));
		assert_eq!(check(&[0, 0, 0], Distances), None);
	}

	/// Lengths 1, 2, …, 14, 15, 15: the deepest code, as Fibonacci-like frequencies give.
	fn deepest() -> Vec<u8> {
		let mut lens: Vec<u8> = (1..=15).collect();
		lens.push(15);
		lens
	}

	#[test]
	fn both_paths_find_every_code() {
		let mut fixed = vec![8u8; 288];
		fixed[144..256].fill(9);
		fixed[256..280].fill(7);
		for lens in [deepest(), vec![3, 3, 3, 3, 3, 2, 4, 4], vec![0, 1], fixed, (1..=11).chain([11]).collect()] {
			let by_table: Decoder<1024, 288> = read(&lens, CodeKind::Literals).unwrap();
			// A table for codes of one bit leaves the others to the long path.
			let by_limits: Decoder<2, 288> = read(&lens, CodeKind::Literals).unwrap();
			let codes = Shape::new(&lens).reversed_codes(&lens);
			for (sym, &l) in lens.iter().enumerate().filter(|(_, l)| **l != 0) {
				// The code, then a run of ones that is no part of it.
				let mut w = BitWriter::default();
				w.bits(u32::from(codes[sym]), u32::from(l));
				w.bits(0xFFFF, 16);
				let bytes = w.finish();
				let expected = Entry::meanings(CodeKind::Literals)[sym].coded(l.into());
				let mut fast = BitReader::new(&bytes, 0);
				let mut long = BitReader::new(&bytes, 0);
				assert_eq!(by_table.decode(&mut fast), Ok(expected), "table path, lengths {lens:?}");
				assert_eq!(by_limits.decode(&mut long), Ok(expected), "long path, lengths {lens:?}");
				assert_eq!(fast.n, long.n, "both read {l} bits");
			}
		}
	}

	#[test]
	fn refuses_bits_that_are_no_code() {
		// One code of length 1, "0": a 1 bit is no code.
		let decoder = read::<256>(&[0, 1], CodeKind::Distances).unwrap();
		let mut r = BitReader::new(&[0xFF, 0xFF], 0);
		assert_eq!(decoder.decode(&mut r), Err(Error::corrupt(0, Fault::UnknownCode)));
		// A code with no codes refuses everything.
		let decoder = read::<256>(&[0, 0], CodeKind::Distances).unwrap();
		let mut r = BitReader::new(&[0, 0], 0);
		assert!(matches!(decoder.decode(&mut r), Err(Error::Corrupt { fault: Fault::UnknownCode, .. })));
	}

	#[test]
	fn input_ending_inside_a_code_is_cut_short() {
		let lens = deepest();
		let decoder = read::<256>(&lens, CodeKind::Literals).unwrap();
		// Fourteen 1 bits start the two 15-bit codes; the input ends before the fifteenth.
		let mut r = BitReader::new(&[0xFF], 0);
		assert_eq!(decoder.decode(&mut r), Err(Error::CutShort { len: 1 }));
		// And a short code, on the table path.
		let decoder = read::<256>(&[1, 2, 2], CodeKind::Literals).unwrap();
		let mut r = BitReader::new(&[], 0);
		assert_eq!(decoder.decode(&mut r), Err(Error::CutShort { len: 0 }));
	}
}
