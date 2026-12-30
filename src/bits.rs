//! Bit-level reading and writing, least significant bit of each byte first (RFC 1951 §3.1.1).

use crate::output::Output;
use crate::{Error, Result};

/// Reads bits from the lowest bit of each byte up, a word at a time. `buf` holds `n` bits not
/// yet read; any bits above them are the input's next bits too, or zeros past its end.
///
/// The input may be one piece of a longer stream: [`resume`](Self::resume) starts with the bits
/// the piece before left unread, and [`suspend`](Self::suspend) gives those this one leaves.
pub(crate) struct BitReader<'a> {
	pub(crate) data: &'a [u8],
	/// How many bytes of the stream came before `data`, those `buf` started with included.
	before: usize,
	/// The next byte of `data` not yet in `buf`.
	pos: usize,
	pub(crate) buf: u64,
	pub(crate) n: u32,
}

/// Bits taken from one piece of input and not yet read.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Held {
	buf: u64,
	n: u32,
}

/// A place in the input to go back to.
#[derive(Clone, Copy)]
pub(crate) struct Mark {
	pub(crate) pos: usize,
	pub(crate) buf: u64,
	pub(crate) n: u32,
}

impl<'a> BitReader<'a> {
	/// A reader of `data` from byte `start`.
	pub(crate) fn new(data: &'a [u8], start: usize) -> Self {
		BitReader { data, before: 0, pos: start, buf: 0, n: 0 }
	}

	/// A reader of `data`, the piece of a stream that follows the `before` bytes whose unread bits
	/// are `held`.
	pub(crate) fn resume(data: &'a [u8], before: usize, held: Held) -> Self {
		BitReader { data, before, pos: 0, buf: held.buf, n: held.n }
	}

	/// Stop reading this piece after a step that needed more than it has: all of it is taken, and
	/// what is left unread is held.
	pub(crate) fn suspend_for_more(mut self) -> (Held, usize) {
		self.fill(56);
		debug_assert_eq!(self.pos, self.data.len(), "a step needs less than 56 bits");
		(self.held(), self.pos)
	}

	/// Stop reading this piece here, giving back the whole bytes read ahead: the bits held of a byte
	/// partly read, and how many bytes were taken.
	pub(crate) fn suspend(mut self) -> (Held, usize) {
		let back = ((self.n / 8) as usize).min(self.pos);
		self.pos -= back;
		self.n -= back as u32 * 8;
		(self.held(), self.pos)
	}

	fn held(&self) -> Held {
		// The bits above the first `n` are the next piece's to give.
		Held { buf: if self.n < 64 { self.buf & ((1 << self.n) - 1) } else { self.buf }, n: self.n }
	}

	#[inline]
	pub(crate) fn mark(&self) -> Mark {
		Mark { pos: self.pos, buf: self.buf, n: self.n }
	}

	pub(crate) fn back_to(&mut self, mark: Mark) {
		Mark { pos: self.pos, buf: self.buf, n: self.n } = mark;
	}

	/// Read something whole or not at all: when the input ends inside it, nothing of it is read.
	#[inline]
	pub(crate) fn step<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
		let mark = self.mark();
		let result = read(self);
		if matches!(result, Err(Error::CutShort { .. })) {
			self.back_to(mark);
		}
		result
	}

	/// Make `buf` hold at least `want` bits (at most 56), if there are that many left.
	///
	/// Away from the end of the input this is the refill published as "Variant 4" in Fabian Giesen's "Reading bits in far too many ways
	/// (part 2)" (<https://fgiesen.wordpress.com/2018/02/20/reading-bits-in-far-too-many-ways-part-2/>), which credits an earlier use to
	/// Eric Biggers' Xpack: eight bytes are read and put above the `n` bits held, but only the whole bytes that leave `n` from 56 to 63
	/// are counted as taken. The bits above `n` are then the start of the next byte, which the next refill puts there again, unchanged.
	#[inline]
	pub(crate) fn fill(&mut self, want: u32) {
		if self.n >= want {
			return;
		}
		if let Some(word) = self.data.get(self.pos..self.pos + 8) {
			let word = u64::from_le_bytes(word.try_into().expect("an 8-byte slice"));
			self.buf |= word << self.n;
			let bytes = (63 - self.n) / 8;
			self.pos += bytes as usize;
			self.n += bytes * 8;
			return;
		}
		while self.n <= 56 {
			let Some(&b) = self.data.get(self.pos) else { break };
			self.buf |= u64::from(b) << self.n;
			self.pos += 1;
			self.n += 8;
		}
	}

	/// Drop `count` bits already looked at.
	#[inline]
	pub(crate) fn consume(&mut self, count: u32) -> Result<()> {
		if count > self.n {
			return Err(self.cut_short());
		}
		self.buf >>= count;
		self.n -= count;
		Ok(())
	}

	#[inline]
	pub(crate) fn bits(&mut self, count: u32) -> Result<u32> {
		self.fill(count);
		let v = (self.buf & ((1u64 << count) - 1)) as u32;
		self.consume(count)?;
		Ok(v)
	}

	/// Skip to the next byte boundary.
	pub(crate) fn align(&mut self) {
		self.buf >>= self.n % 8;
		self.n -= self.n % 8;
	}

	/// The position in the stream just past the input read so far, a byte partly read counting as
	/// read.
	pub(crate) fn used(&self) -> usize {
		self.before + self.pos - (self.n / 8) as usize
	}

	/// The error for input that ends too soon.
	pub(crate) fn cut_short(&self) -> Error {
		Error::CutShort { len: self.before + self.data.len() }
	}

	/// Append up to `len` whole bytes to `out`, fewer when the data ends first, and say how many;
	/// the reader must be aligned.
	pub(crate) fn take_up_to(&mut self, len: usize, out: &mut Output) -> usize {
		debug_assert_eq!(self.n % 8, 0);
		let held = ((self.n / 8) as usize).min(len);
		out.extend(&self.buf.to_le_bytes()[..held]);
		if held == len {
			self.buf = self.buf.checked_shr(held as u32 * 8).unwrap_or(0);
			self.n -= held as u32 * 8;
			return len;
		}
		// Nothing is held now, so what `buf` has seen of the bytes ahead must go too.
		self.buf = 0;
		self.n = 0;
		let rest = &self.data[self.pos..];
		let rest = &rest[..rest.len().min(len - held)];
		out.extend(rest);
		self.pos += rest.len();
		held + rest.len()
	}
}

/// Packs bits from the lowest bit of each byte up.
#[derive(Default)]
pub(crate) struct BitWriter {
	out: Vec<u8>,
	acc: u64,
	n: u32,
}

impl BitWriter {
	pub(crate) fn bits(&mut self, value: u32, count: u32) {
		self.acc |= (value as u64) << self.n;
		self.n += count;
		while self.n >= 8 {
			self.out.push(self.acc as u8);
			self.acc >>= 8;
			self.n -= 8;
		}
	}

	pub(crate) fn align(&mut self) {
		if self.n > 0 {
			self.out.push(self.acc as u8);
			self.acc = 0;
			self.n = 0;
		}
	}

	/// Whole bytes; the writer must be aligned.
	pub(crate) fn bytes(&mut self, b: &[u8]) {
		debug_assert_eq!(self.n, 0);
		self.out.extend_from_slice(b);
	}

	/// Move the whole bytes written so far to the end of `to`.
	pub(crate) fn give(&mut self, to: &mut Vec<u8>) {
		to.append(&mut self.out);
	}

	pub(crate) fn finish(mut self) -> Vec<u8> {
		self.align();
		self.out
	}
}
