//! What the decoder is tested against: a decoder that does as RFC 1951 tells it, a bit and a byte
//! at a time, and streams of every shape for both to decode.

use crate::bits::BitWriter;
use crate::deflate::{CODE_LENGTH_ORDER, DISTANCE_EXTRA_BITS, DISTANCE_FIRST, END_OF_BLOCK, LENGTH_EXTRA_BITS, LENGTH_FIRST, fixed_literal_lengths};
use crate::huffman::Shape;
use crate::{Error, Fault, Result};

/// The most bits in a code (RFC 1951 3.2.7).
const LONGEST_CODE: u8 = 15;

/// What decoding some data gave.
#[derive(Debug, PartialEq)]
pub(crate) struct Decoded {
	/// All the output before the end or the error.
	pub(crate) output: Vec<u8>,
	pub(crate) result: Result<()>,
	/// How many bytes of the input were read, one partly read counting as read.
	pub(crate) used: usize,
}

/// Decode the deflate data at the start of `data`, to at most `max_len` bytes, or until there are at
/// least `stop`.
pub(crate) fn decode(data: &[u8], max_len: usize, stop: usize) -> Decoded {
	let mut plain = Plain { data, bit: 0, output: Vec::new(), max_len, stop };
	let result = plain.blocks();
	Decoded { output: plain.output, result, used: plain.bit.div_ceil(8) }
}

struct Plain<'a> {
	data: &'a [u8],
	/// How many bits have been read.
	bit: usize,
	output: Vec<u8>,
	max_len: usize,
	stop: usize,
}

/// A code as the binary tree of RFC 1951 3.2.1: from the root, each bit read says which way to go, to the symbol at a leaf.
struct Code {
	/// The root first.
	nodes: Vec<Node>,
	/// How many symbols have a code, or are to have one.
	used: usize,
	fit: Fit,
}

#[derive(Clone, Copy)]
enum Node {
	/// No code comes here.
	Bare,
	Leaf(usize),
	/// The nodes that a 0 and a 1 lead to.
	Fork([usize; 2]),
}

/// Whether the symbols fill their tree.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
	Complete,
	/// Some bits lead to no symbol.
	Bare,
	/// Some symbols have no place left.
	Crowded,
}

impl Plain<'_> {
	fn bits(&mut self, count: usize) -> Result<usize> {
		let mut value = 0;
		for i in 0..count {
			let byte = self.data.get(self.bit / 8).ok_or(Error::CutShort { len: self.data.len() })?;
			value |= usize::from(byte >> (self.bit % 8) & 1) << i;
			self.bit += 1;
		}
		Ok(value)
	}

	fn corrupt<T>(&self, fault: Fault) -> Result<T> {
		Err(Error::corrupt(self.bit.div_ceil(8), fault))
	}

	fn full(&self) -> bool {
		self.output.len() >= self.stop
	}

	fn blocks(&mut self) -> Result<()> {
		let mut last = false;
		while !last && !self.full() {
			last = self.bits(1)? == 1;
			match self.bits(2)? {
				0 => self.stored()?,
				1 => {
					let distances = Code::new(&[5; 32]);
					self.symbols(&Code::new(&fixed_literal_lengths()), &distances)?;
				}
				2 => self.dynamic()?,
				_ => return self.corrupt(Fault::ReservedBlockType),
			}
		}
		Ok(())
	}

	fn stored(&mut self) -> Result<()> {
		self.bit = self.bit.next_multiple_of(8);
		let len = self.bits(16)?;
		if self.bits(16)? != !len & 0xFFFF {
			return Err(Error::corrupt(self.bit / 8 - 4, Fault::StoredLengthCheck));
		}
		for _ in 0..len {
			if self.full() {
				return Ok(());
			}
			if self.output.len() >= self.max_len {
				return Err(Error::TooLarge { limit: self.max_len });
			}
			let byte = self.bits(8)?;
			self.output.push(byte as u8);
		}
		Ok(())
	}

	fn dynamic(&mut self) -> Result<()> {
		let (literals, distances, sent) = (self.bits(5)? + 257, self.bits(5)? + 1, self.bits(4)? + 4);
		if literals > 286 || distances > 30 {
			return self.corrupt(Fault::TooManyCodes);
		}
		let mut lens = [0; 19];
		for &symbol in &CODE_LENGTH_ORDER[..sent] {
			lens[symbol] = self.bits(3)? as u8;
		}
		let code = Code::new(&lens);
		self.check(&code, false, false)?;
		let mut lens = Vec::new();
		while lens.len() < literals + distances {
			let (len, times) = match self.symbol(&code)? {
				16 => match lens.last() {
					Some(&len) => (len, 3 + self.bits(2)?),
					None => return self.corrupt(Fault::RepeatWithNoLength),
				},
				17 => (0, 3 + self.bits(3)?),
				18 => (0, 11 + self.bits(7)?),
				len => (len as u8, 1),
			};
			lens.extend(std::iter::repeat_n(len, times));
		}
		if lens.len() > literals + distances {
			return self.corrupt(Fault::LengthsOverrun);
		}
		if lens[END_OF_BLOCK] == 0 {
			return self.corrupt(Fault::NoEndOfBlock);
		}
		let (literals, distances) = (Code::new(&lens[..literals]), Code::new(&lens[literals..]));
		self.check(&literals, true, false)?;
		self.check(&distances, true, true)?;
		self.symbols(&literals, &distances)
	}

	/// That the code is complete, or has one code of one bit and `may_be_one`, or none and
	/// `may_be_none`.
	fn check(&self, code: &Code, may_be_one: bool, may_be_none: bool) -> Result<()> {
		let is_one_bit = matches!(code.nodes[0], Node::Fork([zero, _]) if matches!(code.nodes[zero], Node::Leaf(_)));
		match code.fit {
			Fit::Complete => Ok(()),
			Fit::Crowded => self.corrupt(Fault::OverSubscribedCode),
			Fit::Bare if may_be_one && code.used == 1 && is_one_bit || may_be_none && code.used == 0 => Ok(()),
			Fit::Bare => self.corrupt(Fault::IncompleteCode),
		}
	}

	/// The symbol whose code comes next. Bits that lead to none are read to the length of the longest code before they are refused.
	fn symbol(&mut self, code: &Code) -> Result<usize> {
		let start = self.bit;
		let mut at = 0;
		for _ in 0..LONGEST_CODE {
			let bit = self.bits(1)?;
			if let Node::Fork(ways) = code.nodes[at] {
				at = ways[bit];
			}
			if let Node::Leaf(symbol) = code.nodes[at] {
				return Ok(symbol);
			}
		}
		Err(Error::corrupt(start.div_ceil(8), Fault::UnknownCode))
	}

	fn symbols(&mut self, literals: &Code, distances: &Code) -> Result<()> {
		while !self.full() {
			let symbol = self.symbol(literals)?;
			if symbol == END_OF_BLOCK {
				return Ok(());
			}
			let Some(i) = symbol.checked_sub(END_OF_BLOCK + 1) else {
				if self.output.len() >= self.max_len {
					return Err(Error::TooLarge { limit: self.max_len });
				}
				self.output.push(symbol as u8);
				continue;
			};
			if i >= LENGTH_FIRST.len() {
				return self.corrupt(Fault::InvalidSymbol);
			}
			let len = usize::from(LENGTH_FIRST[i]) + self.bits(LENGTH_EXTRA_BITS[i].into())?;
			let i = self.symbol(distances)?;
			if i >= DISTANCE_FIRST.len() {
				return self.corrupt(Fault::InvalidSymbol);
			}
			let distance = usize::from(DISTANCE_FIRST[i]) + self.bits(DISTANCE_EXTRA_BITS[i].into())?;
			if distance > self.output.len() {
				return self.corrupt(Fault::DistanceBeforeStart);
			}
			if self.output.len() + len > self.max_len {
				return Err(Error::TooLarge { limit: self.max_len });
			}
			for _ in 0..len {
				self.output.push(self.output[self.output.len() - distance]);
			}
		}
		Ok(())
	}
}

impl Code {
	/// RFC 1951 3.2.2 gives two rules: shorter codes come before longer ones, and codes of one length come in the order of their symbols. So the
	/// tree is grown a level at a time, and at each the symbols of that length take the leftmost places.
	fn new(lens: &[u8]) -> Code {
		let used = lens.iter().filter(|&&len| len != 0).count();
		let mut nodes = vec![Node::Bare];
		// The places of one level that are not taken, from the left.
		let mut places = vec![0];
		let mut left = used;
		for len in 1..=LONGEST_CODE {
			if left == 0 {
				break;
			}
			let mut below = Vec::with_capacity(2 * places.len());
			for place in places {
				let ways = [nodes.len(), nodes.len() + 1];
				nodes.extend([Node::Bare; 2]);
				nodes[place] = Node::Fork(ways);
				below.extend(ways);
			}
			let symbols: Vec<usize> = (0..lens.len()).filter(|&symbol| lens[symbol] == len).collect();
			if symbols.len() > below.len() {
				return Code { nodes, used, fit: Fit::Crowded };
			}
			places = below.split_off(symbols.len());
			for (&place, &symbol) in below.iter().zip(&symbols) {
				nodes[place] = Node::Leaf(symbol);
			}
			left -= symbols.len();
		}
		Code { nodes, used, fit: if places.is_empty() { Fit::Complete } else { Fit::Bare } }
	}
}

/// Deterministic noise (xorshift).
pub(crate) struct Noise(pub(crate) u64);

impl Noise {
	pub(crate) fn next(&mut self) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0
	}

	pub(crate) fn below(&mut self, n: usize) -> usize {
		(self.next() >> 8) as usize % n
	}

	pub(crate) fn one_in(&mut self, n: usize) -> bool {
		self.below(n) == 0
	}
}

/// One block of the fixed codes: `literals`, then a repeat of 3 bytes from `distance` back, however
/// little there is to repeat.
pub(crate) fn repeat_after(literals: &[u8], distance: usize) -> Vec<u8> {
	const FIXED_BLOCK: u32 = 1;
	let lens = fixed_literal_lengths();
	let codes = Shape::new(&lens).reversed_codes(&lens);
	let mut w = BitWriter::default();
	w.bits(1, 1);
	w.bits(FIXED_BLOCK, 2);
	// The first length symbol is a length of 3.
	for symbol in literals.iter().map(|&byte| usize::from(byte)).chain([END_OF_BLOCK + 1]) {
		w.bits(codes[symbol].into(), lens[symbol].into());
	}
	let symbol = DISTANCE_FIRST.iter().rposition(|&first| usize::from(first) <= distance).expect("a distance is 1 or more");
	w.bits(Shape::new(&[5; 32]).reversed_codes(&[5; 32])[symbol].into(), 5);
	w.bits((distance - usize::from(DISTANCE_FIRST[symbol])) as u32, DISTANCE_EXTRA_BITS[symbol].into());
	w.bits(codes[END_OF_BLOCK].into(), lens[END_OF_BLOCK].into());
	w.finish()
}

/// Deflate data that no compressor would write: blocks of every kind, codes of every shape, repeats
/// of every length and distance, in any order. Mostly good; `faulty` puts faults in some.
pub(crate) fn stream(noise: &mut Noise, faulty: bool) -> Vec<u8> {
	let mut maker = Maker { w: BitWriter::default(), len: 0, faulty, noise };
	let blocks = 1 + maker.noise.below(4);
	for i in 1..=blocks {
		maker.block(i == blocks);
	}
	maker.w.finish()
}

struct Maker<'a> {
	w: BitWriter,
	/// How much output there is so far.
	len: usize,
	faulty: bool,
	noise: &'a mut Noise,
}

impl Maker<'_> {
	fn fault(&mut self, one_in: usize) -> bool {
		self.faulty && self.noise.one_in(one_in)
	}

	fn block(&mut self, last: bool) {
		self.w.bits(last.into(), 1);
		match self.noise.below(5) {
			0 => {
				self.w.bits(0, 2);
				self.w.align();
				let len = if self.noise.one_in(4) { 0 } else { self.noise.below(300) };
				let check = if self.fault(8) { 0 } else { !(len as u32) & 0xFFFF };
				self.w.bits(len as u32, 16);
				self.w.bits(check, 16);
				for _ in 0..len {
					let byte = self.noise.below(256);
					self.w.bits(byte as u32, 8);
				}
				self.len += len;
			}
			1 => {
				self.w.bits(1, 2);
				self.symbols(&fixed_literal_lengths(), &[5; 32]);
			}
			_ => {
				self.w.bits(2, 2);
				self.dynamic();
			}
		}
	}

	/// The lengths of a complete code of some of `most` symbols: a tree whose leaves split until
	/// there are enough. Of one symbol, one bit; of none, nothing.
	fn code(&mut self, most: usize, used: usize) -> Vec<u8> {
		let mut leaves = vec![0u8];
		// Splitting the last leaf again and again gives the longest codes.
		let deep = self.noise.one_in(2);
		while leaves.len() < used {
			let i = if deep && !self.noise.one_in(4) { leaves.len() - 1 } else { self.noise.below(leaves.len()) };
			if leaves[i] == 15 {
				let shortest = (0..leaves.len()).min_by_key(|&i| leaves[i]).expect("there is a leaf");
				leaves.swap(i, shortest);
			}
			let len = leaves[i] + 1;
			leaves[i] = len;
			leaves.push(len);
		}
		let mut lens = vec![0; most];
		if used == 0 {
			return lens;
		}
		if used == 1 {
			leaves[0] = 1;
		}
		for len in leaves {
			let mut symbol = self.noise.below(most);
			while lens[symbol] != 0 {
				symbol = (symbol + 1) % most;
			}
			lens[symbol] = len;
		}
		lens
	}

	fn dynamic(&mut self) {
		let literals = 257 + self.noise.below(30);
		let used = 2 + if self.noise.one_in(2) { self.noise.below(20) } else { self.noise.below(literals - 2) };
		let mut lens = self.code(literals, used);
		if lens[END_OF_BLOCK] == 0 && !self.fault(20) {
			let other = lens.iter().position(|&len| len != 0).expect("two symbols are used");
			lens.swap(other, END_OF_BLOCK);
		}
		let distances = 1 + self.noise.below(30);
		let used = self.noise.below(distances + 1);
		lens.extend(self.code(distances, used));
		if self.fault(6) {
			let i = self.noise.below(lens.len());
			lens[i] = self.noise.below(16) as u8;
		}
		self.w.bits(literals as u32 - 257, 5);
		self.w.bits(distances as u32 - 1, 5);
		self.w.bits(15, 4);
		// Thirteen codes of four bits and six of five.
		let code: Vec<u8> = (0..19).map(|symbol| if symbol < 13 { 4 } else { 5 }).collect();
		for symbol in CODE_LENGTH_ORDER {
			self.w.bits(code[symbol].into(), 3);
		}
		let codes = Shape::new(&code).reversed_codes(&code);
		let mut i = 0;
		while i < lens.len() {
			let run = lens[i..].iter().take_while(|&&len| len == lens[i]).count();
			let (symbol, extra, extra_bits, times) = match run {
				11.. if lens[i] == 0 => (18, run.min(138) - 11, 7, run.min(138)),
				3.. if lens[i] == 0 => (17, run - 3, 3, run),
				3.. if i > 0 && lens[i - 1] == lens[i] => (16, run.min(6) - 3, 2, run.min(6)),
				_ => (usize::from(lens[i]), 0, 0, 1),
			};
			self.w.bits(codes[symbol].into(), code[symbol].into());
			self.w.bits(extra as u32, extra_bits);
			i += times;
		}
		let (literals, distances) = lens.split_at(literals);
		self.symbols(literals, distances);
	}

	fn symbols(&mut self, literals: &[u8], distances: &[u8]) {
		let (literal_codes, distance_codes) = (Shape::new(literals).reversed_codes(literals), Shape::new(distances).reversed_codes(distances));
		let used = |lens: &[u8]| lens.iter().enumerate().filter(|(_, len)| **len != 0).map(|(symbol, _)| symbol).collect::<Vec<_>>();
		let (bytes, repeats): (Vec<_>, Vec<_>) = used(literals).into_iter().filter(|&symbol| symbol != END_OF_BLOCK).partition(|&symbol| symbol < END_OF_BLOCK);
		let distances_used = used(distances);
		let repeat_one_in = 1 + self.noise.below(12);
		let count = if self.noise.one_in(3) { self.noise.below(1_500) } else { self.noise.below(40) };
		for _ in 0..count {
			// The symbols 286, 287 and the distances 30 and 31 are faults in themselves.
			let never = self.fault(200);
			let far = self.fault(200);
			let fits = |&symbol: &usize| if symbol < 30 { far || usize::from(DISTANCE_FIRST[symbol]) <= self.len } else { never };
			let distances_that_fit: Vec<_> = distances_used.iter().copied().filter(fits).collect();
			let repeats: Vec<_> = repeats.iter().copied().filter(|&symbol| symbol < 286 || never).collect();
			if !repeats.is_empty() && !distances_that_fit.is_empty() && self.noise.one_in(repeat_one_in) {
				let symbol = repeats[self.noise.below(repeats.len())];
				self.w.bits(literal_codes[symbol].into(), literals[symbol].into());
				let Some(&extra_bits) = LENGTH_EXTRA_BITS.get(symbol - 257) else { continue };
				let extra = self.noise.below(1 << extra_bits);
				self.w.bits(extra as u32, extra_bits.into());
				let len = usize::from(LENGTH_FIRST[symbol - 257]) + extra;
				let symbol = distances_that_fit[self.noise.below(distances_that_fit.len())];
				self.w.bits(distance_codes[symbol].into(), distances[symbol].into());
				let Some(&extra_bits) = DISTANCE_EXTRA_BITS.get(symbol) else { continue };
				let room = self.len.saturating_sub(DISTANCE_FIRST[symbol].into()) + 1;
				let extra = self.noise.below(if far { 1 << extra_bits } else { room.min(1 << extra_bits) });
				self.w.bits(extra as u32, extra_bits.into());
				self.len += len;
			} else if !bytes.is_empty() {
				let symbol = bytes[self.noise.below(bytes.len())];
				self.w.bits(literal_codes[symbol].into(), literals[symbol].into());
				self.len += 1;
			}
		}
		self.w.bits(literal_codes[END_OF_BLOCK].into(), literals[END_OF_BLOCK].into());
	}
}
