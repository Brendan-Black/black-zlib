//! The deflate decoder (RFC 1951): a machine that stops where its input or its room for output
//! runs out, and goes on from there. The whole-buffer calls run it once over all the input;
//! the incremental ones run it again for each piece.

use crate::bits::{BitReader, Mark};
use crate::deflate::{CODE_LENGTH_ORDER, DISTANCE_SYMBOLS, END_OF_BLOCK, FIXED_DISTANCE_LENGTH, LITERAL_SYMBOLS, LONGEST_MATCH, fixed_literal_lengths};
use crate::error::Fault;
use crate::huffman::{CodeKind, Decoder, DistanceDecoder, Entry, LengthsDecoder, LiteralDecoder};
use crate::output::{Output, repeat};
use crate::{Error, Result};

/// How much output to make room for at the start: all of it when the limit is the size the
/// caller expects (as a git pack's entries give it), and no more than this when it's only a
/// bound.
pub(crate) const FIRST_RESERVE: usize = 1 << 16;

/// Decompress the deflate data starting at byte `start` of `data`, appending to `out`, until
/// the final block ends or `out` holds at least `stop` bytes. `out` may never hold more than
/// `max_len` bytes. What it holds already counts towards both, and is out of reach of the data's
/// repeats. Gives the position just past the input read; errors give positions in
/// `data`.
pub(crate) fn inflate_into(data: &[u8], start: usize, out: &mut Vec<u8>, max_len: usize, stop: usize) -> Result<usize> {
	let mut r = BitReader::new(data, start);
	let bounds = Bounds { max_len: max_len.saturating_sub(out.len()), stop: stop.saturating_sub(out.len()) };
	let mut output = Output::after(std::mem::take(out));
	output.reserve(bounds.room_limit().min(FIRST_RESERVE));
	let ran = Inflater::new().run(&mut r, &mut output, bounds);
	*out = output.into_bytes();
	match ran {
		Ok(_) => Ok(r.used()),
		Err(Error::TooLarge { .. }) => Err(Error::TooLarge { limit: max_len }),
		Err(error) => Err(error),
	}
}

/// How long the stream's output may get.
#[derive(Clone, Copy)]
pub(crate) struct Bounds {
	/// Going past this length is [`Error::TooLarge`], with this as its limit.
	pub(crate) max_len: usize,
	/// At this length or more, the machine stops and can go on later.
	pub(crate) stop: usize,
}

impl Bounds {
	/// The most output there can be: a repeat may start just short of `stop`.
	fn room_limit(self) -> usize {
		self.max_len.min(self.stop.saturating_add(LONGEST_MATCH))
	}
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
	pub(crate) fn run(&mut self, r: &mut BitReader, out: &mut Output, bounds: Bounds) -> Result<Stopped> {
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

/// How much of a block's symbols were decoded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockPart {
	/// All of them, with the end-of-block symbol.
	Whole,
	/// Those that brought the output to [`Bounds::stop`].
	Start,
}

/// Decode a block's symbols into `out`, returning early once it holds at least `bounds.stop` bytes.
fn inflate_symbols(r: &mut BitReader, out: &mut Output, lit: &LiteralDecoder, dist: &DistanceDecoder, bounds: Bounds) -> Result<BlockPart> {
	out.make_room(LONGEST_MATCH, bounds.room_limit());
	loop {
		if inflate_most_symbols(r, out, lit, dist, bounds) {
			return Ok(BlockPart::Whole);
		}
		if out.len() >= bounds.stop {
			return Ok(BlockPart::Start);
		}
		out.make_room(LONGEST_MATCH, bounds.room_limit());
		if inflate_symbol(r, out, lit, dist, bounds)? {
			return Ok(BlockPart::Whole);
		}
	}
}

/// Decode a block's symbols while there is input and room enough for any symbol, and say whether
/// the block ended. Stops before a symbol that needs a closer look, whatever the reason, and
/// leaves it to [`inflate_symbol`]: near the end of the input or the room, at a bound, and at
/// damage.
fn inflate_most_symbols(r: &mut BitReader, out: &mut Output, lit: &LiteralDecoder, dist: &DistanceDecoder, bounds: Bounds) -> bool {
	let data = r.data;
	// The bits from the input's next 8 bytes on make `n` 56 or more; see `BitReader::fill`.
	let filled = |Mark { pos, buf, n }: Mark| {
		let word = u64::from_le_bytes(*data.get(pos..)?.first_chunk()?);
		Some(Mark { pos: pos + ((63 - n) / 8) as usize, buf: buf | word << n, n: n | 56 })
	};
	let past = |Mark { pos, buf, n }: Mark, bits: u32| Mark { pos, buf: buf >> bits, n: n - bits };
	// The input's last symbols all stop here, before the time it takes to set up the rest.
	if filled(r.mark()).is_none() {
		return false;
	}
	let (bytes, out_len) = out.parts();
	let bytes_end = bytes.len().min(bounds.max_len);
	let bytes = &mut bytes[..bytes_end];
	let literals_end = bytes.len().min(bounds.stop);
	let mut len = *out_len;
	// Where the next symbol starts.
	let mut at = r.mark();
	let ended = loop {
		let Some(mut ahead) = filled(at) else { break false };
		if len >= literals_end {
			break false;
		}
		let mut entry = lit.find(ahead.buf);
		// Three literals take at most 45 of the 56 bits.
		if entry.is_literal() {
			bytes[len] = entry.value() as u8;
			len += 1;
			ahead = past(ahead, entry.all_bits());
			at = ahead;
			if len >= literals_end {
				break false;
			}
			entry = lit.find(ahead.buf);
			if entry.is_literal() {
				bytes[len] = entry.value() as u8;
				len += 1;
				ahead = past(ahead, entry.all_bits());
				at = ahead;
				if len >= literals_end {
					break false;
				}
				entry = lit.find(ahead.buf);
				if entry.is_literal() {
					bytes[len] = entry.value() as u8;
					len += 1;
					at = past(ahead, entry.all_bits());
					continue;
				}
			}
		}
		if !entry.is_repeat() {
			if entry.is_end_of_block() {
				at = past(ahead, entry.all_bits());
				break true;
			}
			break false;
		}
		// At least 26 bits are left: enough for any length, not for the distance after it.
		let count = entry.value_with_extra(ahead.buf);
		let Some(ahead) = filled(past(ahead, entry.all_bits())) else { break false };
		let entry = dist.find(ahead.buf);
		let distance = entry.value_with_extra(ahead.buf);
		if !entry.is_repeat() || distance > len || count > bytes.len() - len {
			break false;
		}
		repeat(bytes, len, distance, count);
		len += count;
		at = past(ahead, entry.all_bits());
	};
	*out_len = len;
	r.back_to(at);
	ended
}

/// Decode one symbol into `out`, which has room for it if `bounds` do, and say whether it was the
/// block's end.
fn inflate_symbol(r: &mut BitReader, out: &mut Output, lit: &LiteralDecoder, dist: &DistanceDecoder, bounds: Bounds) -> Result<bool> {
	let too_large = Error::TooLarge { limit: bounds.max_len };
	let mark = r.mark();
	let symbol = lit.decode(r)?;
	let (bytes, len) = out.parts();
	if symbol.is_literal() {
		if *len >= bounds.max_len {
			return Err(too_large);
		}
		bytes[*len] = symbol.value() as u8;
		*len += 1;
		return Ok(false);
	}
	if symbol.is_end_of_block() {
		return Ok(true);
	}
	let (count, distance) = match read_repeat(r, symbol, dist) {
		Ok(repeat) => repeat,
		Err(error) => {
			if matches!(error, Error::CutShort { .. }) {
				r.back_to(mark);
			}
			return Err(error);
		}
	};
	if distance > *len {
		return Err(Error::corrupt(r.used(), Fault::DistanceBeforeStart));
	}
	if *len + count > bounds.max_len {
		return Err(too_large);
	}
	repeat(bytes, *len, distance, count);
	*len += count;
	Ok(false)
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

#[cfg(test)]
mod tests {
	use super::*;
	use crate::plain::{Decoded, Noise, decode, stream};
	use crate::{checksum, zlib};

	/// Check that `data` gives the same as the plain decoder's `expected`, whether it is all there is or
	/// its output goes after another stream's.
	fn assert_inflates(data: &[u8], max_len: usize, stop: usize, expected: &Decoded, about: &str) {
		for before in [0, 1, 40_000] {
			let mut output = vec![0xEE; before];
			let (result, used) = match inflate_into(data, 0, &mut output, before + max_len, stop.saturating_add(before)) {
				Ok(used) => (Ok(()), used),
				// Only the piecewise decompressor says what was used up to an error.
				Err(Error::TooLarge { limit }) => (Err(Error::TooLarge { limit: limit - before }), expected.used),
				Err(error) => (Err(error), expected.used),
			};
			let own = output.split_off(before);
			assert!(output.iter().all(|&byte| byte == 0xEE), "{about}: the {before} bytes before stay");
			assert_eq!(&Decoded { output: own, result, used }, expected, "{about}, at most {max_len} bytes, stopping at {stop}, after {before}");
		}
	}

	/// Compare the decoders on `data` at every kind of bound, and give the plain one's answer
	/// without any.
	fn compare(data: &[u8], noise: &mut Noise, about: &str) -> Decoded {
		let whole = decode(data, 1 << 20, usize::MAX);
		assert_inflates(data, 1 << 20, usize::MAX, &whole, about);
		let len = whole.output.len();
		for (max_len, stop) in [
			(len, usize::MAX),
			(len.saturating_sub(1), usize::MAX),
			(noise.below(len + 1), usize::MAX),
			(len, noise.below(len + 1)),
			(noise.below(len + 1), noise.below(len + 1)),
		] {
			assert_inflates(data, max_len, stop, &decode(data, max_len, stop), about);
		}
		whole
	}

	/// What the piecewise decompressor makes of `data` in a zlib stream, given in two pieces.
	fn in_two(data: &[u8], cut: usize, max_len: usize) -> Decoded {
		let mut decompressor = zlib::Decompressor::new(max_len);
		let mut output = Vec::new();
		let mut feed = || {
			for mut piece in [&b"\x78\x9C"[..], &data[..cut], &data[cut..]] {
				loop {
					let got = decompressor.feed(piece)?;
					output.extend_from_slice(got.output);
					piece = &piece[got.used..];
					match got.status {
						zlib::Status::HasMore => {}
						zlib::Status::NeedsInput => break,
						zlib::Status::Ended => return Ok(()),
					}
				}
			}
			decompressor.finish()
		};
		let result = feed();
		Decoded { output, result, used: decompressor.used() }
	}

	/// The same answer for the data inside a zlib stream, after its header.
	fn wrapped(mut plain: Decoded) -> Decoded {
		plain.used += 2;
		plain.result = plain.result.map_err(|error| match error {
			Error::Corrupt { offset, fault } => Error::corrupt(offset + 2, fault),
			Error::CutShort { len } => Error::CutShort { len: len + 2 },
			other => other,
		});
		plain
	}

	#[test]
	fn agrees_with_the_plain_decoder_on_streams_of_every_shape() {
		let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
		let (mut good, mut bad) = (0, 0);
		for i in 0..500 {
			let faulty = i % 2 == 0;
			let mut data = stream(&mut noise, faulty);
			let len = data.len();
			// What follows decides how near the end of the input the last symbols are.
			data.extend((0..noise.below(20)).map(|_| 0xA5));
			let whole = compare(&data, &mut noise, &format!("stream {i}"));
			if whole.result.is_ok() {
				good += 1;
			} else {
				bad += 1;
				assert!(faulty, "stream {i} is good, not {:?}", whole.result);
			}
			// Damaged, and cut short.
			for _ in 0..4 {
				let (at, bit) = (noise.below(len), noise.below(8));
				data[at] ^= 1 << bit;
				compare(&data, &mut noise, &format!("stream {i}, bit {bit} of byte {at} flipped"));
				data[at] ^= 1 << bit;
				let cut = noise.below(len);
				compare(&data[..cut], &mut noise, &format!("stream {i} cut at {cut}"));
			}
		}
		assert!(good > 300 && bad > 50, "{good} good, {bad} bad");
	}

	#[test]
	fn agrees_with_the_plain_decoder_wherever_the_input_is_cut() {
		let mut noise = Noise(77);
		for i in 0..40 {
			let mut data = stream(&mut noise, i % 2 == 0);
			data.truncate(400);
			for cut in 0..=data.len() {
				let data = &data[..cut];
				assert_inflates(data, 1 << 20, usize::MAX, &decode(data, 1 << 20, usize::MAX), &format!("stream {i} cut at {cut}"));
			}
			let plain = decode(&data, 1 << 20, usize::MAX);
			let good = plain.result.is_ok();
			if good {
				data.truncate(plain.used);
				data.extend(checksum::adler32(&plain.output).to_be_bytes());
			}
			let mut expected = wrapped(plain);
			expected.used += if good { 4 } else { 0 };
			for cut in 0..=data.len() {
				assert_eq!(in_two(&data, cut, 1 << 20), expected, "stream {i} in two pieces, cut at {cut}");
			}
		}
	}
}
