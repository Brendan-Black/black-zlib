//! Canonical Huffman codes (RFC 1951 §3.2.2): built from code lengths, checked for
//! completeness, and decoded.
//!
//! The decoder has two paths built from the same counts and first codes. Codes of up to
//! [`TABLE_BITS`] bits are found by one lookup, in a table indexed by the next input bits.
//! Longer codes are found by comparing the next 15 bits, taken most significant first and so
//! left-justified, with each length's limit: the code's length is the first whose limit is
//! above them (Moffat and Turpin, "On the implementation of minimum redundancy prefix codes",
//! 1997).

use crate::bits::BitReader;
use crate::error::Fault;
use crate::{Error, Result};

/// The longest code deflate allows.
pub(crate) const MAX_BITS: u32 = 15;
/// The most bits the lookup table is indexed by; codes longer than this take the long path.
pub(crate) const TABLE_BITS: u32 = 10;
/// The sum of 2^(15 − length) over a complete code's lengths.
const COMPLETE: u32 = 1 << MAX_BITS;

/// A canonical code's shape: how many codes have each length, and each length's first code.
pub(crate) struct Shape {
	count: [u32; 16],
	first: [u32; 16],
}

impl Shape {
	pub(crate) fn new(lens: &[u8]) -> Shape {
		let mut count = [0u32; 16];
		for &l in lens.iter().filter(|&&l| l != 0) {
			count[l as usize] += 1;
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

/// The low `len` bits of `code`, in the opposite order.
fn reverse(code: u32, len: u32) -> u16 {
	(code as u16).reverse_bits() >> (16 - len)
}

/// Which of deflate's codes a set of lengths is, which decides the incomplete codes allowed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeKind {
	/// The code-length code of a dynamic block: always complete.
	CodeLengths,
	/// Literal/length codes: complete, or one code of length 1.
	Literals,
	/// Distance codes: complete, one code of length 1, or no codes at all.
	Distances,
}

/// A code ready for decoding.
pub(crate) struct Decoder {
	/// By the next `table_bits` input bits: the symbol of the code of at most `table_bits` bits
	/// they start with, shifted up 4, and its length in the low 4 bits; 0 where no such code.
	table: Vec<u16>,
	table_bits: u32,
	/// By length L: (first code of L + count of L) << (15 − L). The limits never fall as L
	/// rises, so the first L whose limit is above a left-justified code is its length.
	limit: [u32; 16],
	first: [u32; 16],
	/// By length L: where L's symbols start in `sorted`.
	start: [u32; 16],
	/// The used symbols in code order: by length, then by symbol.
	sorted: Vec<u16>,
}

impl Decoder {
	/// The code for these lengths, refusing over-subscribed codes and the incomplete codes
	/// `kind` doesn't allow.
	pub(crate) fn new(lens: &[u8], kind: CodeKind) -> std::result::Result<Decoder, Fault> {
		let shape = Shape::new(lens);
		let sum = shape.kraft_sum();
		if sum > COMPLETE {
			return Err(Fault::OverSubscribedCode);
		}
		let allowed = match kind {
			CodeKind::CodeLengths => false,
			CodeKind::Literals => shape.used() == 1 && shape.count[1] == 1,
			CodeKind::Distances => shape.used() == 0 || shape.used() == 1 && shape.count[1] == 1,
		};
		if sum < COMPLETE && !allowed {
			return Err(Fault::IncompleteCode);
		}
		let Shape { count, first } = shape;
		let mut limit = [0u32; 16];
		let mut start = [0u32; 16];
		for l in 1..16 {
			limit[l] = (first[l] + count[l]) << (MAX_BITS as usize - l);
			if l < 15 {
				start[l + 1] = start[l] + count[l];
			}
		}
		let longest = (1..=MAX_BITS).rev().find(|&l| count[l as usize] != 0).unwrap_or(1);
		let table_bits = longest.min(TABLE_BITS);
		let mut table = vec![0u16; 1 << table_bits];
		let mut sorted = vec![0u16; count[1..].iter().sum::<u32>() as usize];
		let mut next = first;
		let mut place = start;
		for (sym, &l) in lens.iter().enumerate() {
			if l == 0 {
				continue;
			}
			let l = u32::from(l);
			sorted[place[l as usize] as usize] = sym as u16;
			place[l as usize] += 1;
			let code = next[l as usize];
			next[l as usize] += 1;
			if l <= table_bits {
				// Every entry whose low `l` bits are this code, reversed, starts with it.
				let entry = (sym as u16) << 4 | l as u16;
				for i in (usize::from(reverse(code, l))..table.len()).step_by(1 << l) {
					table[i] = entry;
				}
			}
		}
		Ok(Decoder { table, table_bits, limit, first, start, sorted })
	}

	/// The next symbol in the input.
	#[inline]
	pub(crate) fn decode(&self, r: &mut BitReader) -> Result<u16> {
		r.fill(MAX_BITS);
		let entry = self.table[(r.buf & ((1 << self.table_bits) - 1)) as usize];
		if entry != 0 {
			r.consume(u32::from(entry & 15))?;
			return Ok(entry >> 4);
		}
		self.decode_long(r)
	}

	/// The next symbol, by comparing the next 15 bits with each length's limit. Decodes any
	/// code, though [`decode`](Self::decode) only sends it those its table doesn't hold.
	pub(crate) fn decode_long(&self, r: &mut BitReader) -> Result<u16> {
		r.fill(MAX_BITS);
		// The next 15 bits in code order, most significant first.
		let x = u32::from(reverse(r.buf as u32 & (COMPLETE - 1), MAX_BITS));
		for l in 1..16 {
			if x < self.limit[l] {
				r.consume(l as u32)?;
				let index = self.start[l] + (x >> (MAX_BITS as usize - l)) - self.first[l];
				return Ok(self.sorted[index as usize]);
			}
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
		assert!(Decoder::new(&lens, CodeKind::Literals).is_ok());
		assert!(Decoder::new(&[5; 32], CodeKind::CodeLengths).is_ok(), "the fixed distance code is complete");
	}

	#[test]
	fn completeness() {
		let check = |lens: &[u8], kind| Decoder::new(lens, kind).err();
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
	fn both_paths_agree() {
		let mut fixed = vec![8u8; 288];
		fixed[144..256].fill(9);
		fixed[256..280].fill(7);
		for lens in [deepest(), vec![3, 3, 3, 3, 3, 2, 4, 4], vec![0, 1], fixed, vec![9; 512]] {
			let decoder = Decoder::new(&lens, CodeKind::Literals).unwrap();
			let codes = Shape::new(&lens).reversed_codes(&lens);
			for (sym, &l) in lens.iter().enumerate().filter(|(_, l)| **l != 0) {
				// The code, then a run of ones that is no part of it.
				let mut w = BitWriter::default();
				w.bits(u32::from(codes[sym]), u32::from(l));
				w.bits(0xFFFF, 16);
				let bytes = w.finish();
				let mut fast = BitReader::new(&bytes, 0);
				let mut long = BitReader::new(&bytes, 0);
				assert_eq!(decoder.decode(&mut fast), Ok(sym as u16), "table path, lengths {lens:?}");
				assert_eq!(decoder.decode_long(&mut long), Ok(sym as u16), "long path, lengths {lens:?}");
				assert_eq!(fast.n, long.n, "both read {l} bits");
			}
		}
	}

	#[test]
	fn refuses_bits_that_are_no_code() {
		// One code of length 1, "0": a 1 bit is no code.
		let decoder = Decoder::new(&[0, 1], CodeKind::Distances).unwrap();
		let mut r = BitReader::new(&[0xFF, 0xFF], 0);
		assert_eq!(decoder.decode(&mut r), Err(Error::corrupt(0, Fault::UnknownCode)));
		// A code with no codes refuses everything.
		let decoder = Decoder::new(&[0, 0], CodeKind::Distances).unwrap();
		let mut r = BitReader::new(&[0, 0], 0);
		assert!(matches!(decoder.decode(&mut r), Err(Error::Corrupt { fault: Fault::UnknownCode, .. })));
	}

	#[test]
	fn input_ending_inside_a_code_is_cut_short() {
		let lens = deepest();
		let decoder = Decoder::new(&lens, CodeKind::Literals).unwrap();
		// Fourteen 1 bits start the two 15-bit codes; the input ends before the fifteenth.
		let mut r = BitReader::new(&[0xFF], 0);
		assert_eq!(decoder.decode(&mut r), Err(Error::CutShort { len: 1 }));
		// And a short code, on the table path.
		let decoder = Decoder::new(&[1, 2, 2], CodeKind::Literals).unwrap();
		let mut r = BitReader::new(&[], 0);
		assert_eq!(decoder.decode(&mut r), Err(Error::CutShort { len: 0 }));
	}
}
