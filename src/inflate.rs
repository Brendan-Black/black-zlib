//! The deflate decoder (RFC 1951): a machine that stops where its input or its room for output
//! runs out, and goes on from there. The whole-buffer calls run it once over all the input;
//! the incremental ones run it again for each piece.

use crate::bits::BitReader;
use crate::deflate::{CODE_LENGTH_ORDER, DISTANCE_SYMBOLS, END_OF_BLOCK, FIXED_DISTANCE_LENGTH, LITERAL_SYMBOLS, fixed_literal_lengths};
use crate::error::Fault;
use crate::huffman::{CodeKind, Decoder, DistanceDecoder, Entry, LengthsDecoder, LiteralDecoder, MAX_BITS};
use crate::{Error, Result};

/// How much output to make room for at the start: all of it when the limit is the size the
/// caller expects (as a git pack's entries give it), and no more than this when it's only a
/// bound.
pub(crate) const FIRST_RESERVE: usize = 1 << 16;

/// Decompress the deflate data starting at byte `start` of `data`, appending to `out`, until
/// the final block ends or `out` holds at least `stop` bytes. `out` may never hold more than
/// `max_len` bytes. Gives the position just past the input read; errors give positions in
/// `data`.
pub(crate) fn inflate_into(data: &[u8], start: usize, out: &mut Vec<u8>, max_len: usize, stop: usize) -> Result<usize> {
	let mut r = BitReader::new(data, start);
	out.reserve(max_len.min(stop).saturating_sub(out.len()).min(FIRST_RESERVE));
	Inflater::new().run(&mut r, out, Bounds { max_len, stop })?;
	Ok(r.used())
}

/// How long the output may get.
#[derive(Clone, Copy)]
pub(crate) struct Bounds {
	/// Going past this length is [`Error::TooLarge`], with this as its limit.
	pub(crate) max_len: usize,
	/// At this length or more, the machine stops and can go on later.
	pub(crate) stop: usize,
}

/// Why the machine stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stopped {
	/// The final block ended.
	Ended,
	/// The output reached [`Bounds::stop`].
	Full,
}

/// Where decoding has got to: between two steps, each read whole or not at all.
pub(crate) struct Inflater {
	state: State,
	/// The current block is the final one.
	last: bool,
	/// The codes of the last dynamic block, which the next one's are read over.
	dynamic: Option<Box<DynamicCodes>>,
}

enum State {
	BlockStart,
	/// A stored block's LEN and NLEN.
	StoredLength,
	Stored {
		left: usize,
	},
	/// A dynamic block's HLIT, HDIST and HCLEN.
	CodeCounts,
	CodeLengthLengths(CodeLengthLengths),
	CodeLengths(CodeLengths),
	Symbols(Codes),
	Ended,
}

/// The code-length code's own lengths, part read.
struct CodeLengthLengths {
	literals: usize,
	distances: usize,
	/// How many are sent, and how many have been read, in [`CODE_LENGTH_ORDER`].
	sent: usize,
	read: usize,
	lens: [u8; 19],
}

/// The code lengths of a dynamic block's two codes, part read.
struct CodeLengths {
	literals: usize,
	/// Literal/length and distance codes together.
	total: usize,
	read: usize,
}

/// Which literal/length and distance codes a block has.
#[derive(Clone, Copy)]
enum Codes {
	Fixed,
	Dynamic,
}

/// A dynamic block's code lengths and codes.
struct DynamicCodes {
	lens: [u8; LITERAL_SYMBOLS + DISTANCE_SYMBOLS],
	lengths: LengthsDecoder,
	literals: LiteralDecoder,
	distances: DistanceDecoder,
}

impl DynamicCodes {
	fn empty() -> DynamicCodes {
		DynamicCodes {
			lens: [0; LITERAL_SYMBOLS + DISTANCE_SYMBOLS],
			lengths: Decoder::empty(CodeKind::CodeLengths),
			literals: Decoder::empty(CodeKind::Literals),
			distances: Decoder::empty(CodeKind::Distances),
		}
	}
}

impl Inflater {
	pub(crate) fn new() -> Inflater {
		Inflater { state: State::BlockStart, last: false, dynamic: None }
	}

	/// Decode from `r`, appending to `out`, until the final block ends or a bound is reached.
	/// [`Error::CutShort`] leaves everything as it was before the step that needed more input,
	/// so the caller may run it again once there is some.
	pub(crate) fn run(&mut self, r: &mut BitReader, out: &mut Vec<u8>, bounds: Bounds) -> Result<Stopped> {
		loop {
			match &mut self.state {
				State::Ended => return Ok(Stopped::Ended),
				_ if out.len() >= bounds.stop => return Ok(Stopped::Full),
				State::BlockStart => {
					let (last, block_type) = r.step(|r| Ok((r.bits(1)? == 1, r.bits(2)?)))?;
					self.last = last;
					self.state = match block_type {
						0 => {
							r.align();
							State::StoredLength
						}
						1 => State::Symbols(Codes::Fixed),
						2 => State::CodeCounts,
						_ => return Err(Error::corrupt(r.used(), Fault::ReservedBlockType)),
					};
				}
				State::StoredLength => {
					let (len, complement) = r.step(|r| Ok((r.bits(16)?, r.bits(16)?)))?;
					if complement != !len & 0xFFFF {
						return Err(Error::corrupt(r.used() - 4, Fault::StoredLengthCheck));
					}
					self.state = State::Stored { left: len as usize };
				}
				State::Stored { left: 0 } => self.end_block(),
				State::Stored { left } => {
					let room = bounds.max_len.saturating_sub(out.len());
					if room == 0 {
						return Err(Error::TooLarge { limit: bounds.max_len });
					}
					let taken = r.take_up_to((*left).min(room).min(bounds.stop - out.len()), out);
					*left -= taken;
					if taken == 0 {
						return Err(r.cut_short());
					}
				}
				State::CodeCounts => {
					let (literals, distances, sent) = r.step(|r| Ok((r.bits(5)? as usize + 257, r.bits(5)? as usize + 1, r.bits(4)? as usize + 4)))?;
					if literals > LITERAL_SYMBOLS || distances > DISTANCE_SYMBOLS {
						return Err(Error::corrupt(r.used(), Fault::TooManyCodes));
					}
					self.state = State::CodeLengthLengths(CodeLengthLengths { literals, distances, sent, read: 0, lens: [0; 19] });
				}
				State::CodeLengthLengths(part) => {
					let codes = self.dynamic.get_or_insert_with(|| Box::new(DynamicCodes::empty()));
					let lengths = part.read_on(r, codes)?;
					self.state = State::CodeLengths(lengths);
				}
				State::CodeLengths(part) => {
					part.read_on(r, self.dynamic.as_mut().expect("the code-length code was read into it"))?;
					self.state = State::Symbols(Codes::Dynamic);
				}
				State::Symbols(codes) => {
					let (lit, dist) = match codes {
						Codes::Fixed => fixed_codes(),
						Codes::Dynamic => {
							let codes = self.dynamic.as_ref().expect("the block's codes were read into it");
							(&codes.literals, &codes.distances)
						}
					};
					if inflate_symbols(r, out, lit, dist, bounds)? == BlockPart::Whole {
						self.end_block();
					}
				}
			}
		}
	}

	fn end_block(&mut self) {
		self.state = if self.last { State::Ended } else { State::BlockStart };
	}
}

impl CodeLengthLengths {
	/// Read the rest, and the code they describe into `codes`.
	fn read_on(&mut self, r: &mut BitReader, codes: &mut DynamicCodes) -> Result<CodeLengths> {
		while self.read < self.sent {
			self.lens[CODE_LENGTH_ORDER[self.read]] = r.bits(3)? as u8;
			self.read += 1;
		}
		codes.lengths.read(&self.lens).map_err(|f| Error::corrupt(r.used(), f))?;
		let total = self.literals + self.distances;
		Ok(CodeLengths { literals: self.literals, total, read: 0 })
	}
}

impl CodeLengths {
	/// Read the rest (RFC 1951 §3.2.7), and the block's literal/length and distance codes into `codes`.
	fn read_on(&mut self, r: &mut BitReader, codes: &mut DynamicCodes) -> Result<()> {
		let lens = &mut codes.lens[..self.total];
		while self.read < lens.len() {
			let i = self.read;
			let (value, repeat) = r.step(|r| {
				Ok(match codes.lengths.decode(r)?.value() {
					sym @ 0..=15 => (sym as u8, 1),
					16 => {
						let Some(&earlier) = i.checked_sub(1).map(|p| &lens[p]) else {
							return Err(Error::corrupt(r.used(), Fault::RepeatWithNoLength));
						};
						(earlier, 3 + r.bits(2)? as usize)
					}
					17 => (0, 3 + r.bits(3)? as usize),
					_ => (0, 11 + r.bits(7)? as usize),
				})
			})?;
			if i + repeat > lens.len() {
				return Err(Error::corrupt(r.used(), Fault::LengthsOverrun));
			}
			lens[i..i + repeat].fill(value);
			self.read += repeat;
		}
		if lens[END_OF_BLOCK] == 0 {
			return Err(Error::corrupt(r.used(), Fault::NoEndOfBlock));
		}
		codes.literals.read(&lens[..self.literals]).map_err(|f| Error::corrupt(r.used(), f))?;
		codes.distances.read(&lens[self.literals..]).map_err(|f| Error::corrupt(r.used(), f))
	}
}

/// The fixed codes, built once. The distance code has all 32 symbols so that it's complete;
/// 30 and 31 decode, and are refused as symbols.
fn fixed_codes() -> (&'static LiteralDecoder, &'static DistanceDecoder) {
	static FIXED: std::sync::OnceLock<(LiteralDecoder, DistanceDecoder)> = std::sync::OnceLock::new();
	let (lit, dist) = FIXED.get_or_init(|| {
		let (mut lit, mut dist) = (Decoder::empty(CodeKind::Literals), Decoder::empty(CodeKind::Distances));
		lit.read(&fixed_literal_lengths()).expect("the fixed literal/length code is complete");
		dist.read(&[FIXED_DISTANCE_LENGTH; 32]).expect("the fixed distance code is complete");
		(lit, dist)
	});
	(lit, dist)
}

/// The most bits one symbol takes: a length code and its extra bits, a distance code and its.
const MOST_SYMBOL_BITS: u32 = MAX_BITS + 5 + MAX_BITS + 13;

/// How much of a block's symbols were decoded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockPart {
	/// All of them, with the end-of-block symbol.
	Whole,
	/// Those that brought the output to [`Bounds::stop`].
	Start,
}

/// Decode a block's symbols into `out`, returning early once it holds at least `bounds.stop` bytes.
fn inflate_symbols(r: &mut BitReader, out: &mut Vec<u8>, lit: &LiteralDecoder, dist: &DistanceDecoder, bounds: Bounds) -> Result<BlockPart> {
	let too_large = Error::TooLarge { limit: bounds.max_len };
	loop {
		if out.len() >= bounds.stop {
			return Ok(BlockPart::Start);
		}
		r.fill(MOST_SYMBOL_BITS);
		// Only near the end of the input can it run out inside a symbol.
		let mark = if r.n < MOST_SYMBOL_BITS { Some(r.mark()) } else { None };
		let symbol = lit.decode(r)?;
		if symbol.is_literal() {
			if out.len() >= bounds.max_len {
				return Err(too_large);
			}
			out.push(symbol.value() as u8);
			continue;
		}
		if symbol.is_end_of_block() {
			return Ok(BlockPart::Whole);
		}
		let (len, d) = match read_repeat(r, symbol, dist) {
			Ok(repeat) => repeat,
			Err(error) => {
				if let (Error::CutShort { .. }, Some(mark)) = (&error, mark) {
					r.back_to(mark);
				}
				return Err(error);
			}
		};
		if d > out.len() {
			return Err(Error::corrupt(r.used(), Fault::DistanceBeforeStart));
		}
		if out.len() + len > bounds.max_len {
			return Err(too_large);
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

/// The rest of the repeat that the literal/length symbol `length` starts: its length and distance.
fn read_repeat(r: &mut BitReader, length: Entry, dist: &DistanceDecoder) -> Result<(usize, usize)> {
	let count = with_extra(r, length)?;
	let distance = dist.decode(r)?;
	Ok((count, with_extra(r, distance)?))
}

/// The length or distance that `symbol` and the extra bits after it give.
fn with_extra(r: &mut BitReader, symbol: Entry) -> Result<usize> {
	if symbol.is_repeat() { Ok(symbol.value() + r.bits(symbol.extra_bits())? as usize) } else { Err(Error::corrupt(r.used(), Fault::InvalidSymbol)) }
}
