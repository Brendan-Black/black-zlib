//! Bit-level reading and writing, least significant bit of each byte first (RFC 1951 §3.1.1).

use crate::{Error, Result};

/// Reads bits from the lowest bit of each byte up, a word at a time. `buf` holds `n` bits not
/// yet read; any bits above them are the input's next bits too, or zeros past its end.
pub(crate) struct BitReader<'a> {
	/// All of the caller's input; positions and error offsets count from its start.
	data: &'a [u8],
	/// The next byte not yet in `buf`.
	pos: usize,
	pub(crate) buf: u64,
	pub(crate) n: u32,
}

impl<'a> BitReader<'a> {
	/// A reader of `data` from byte `start`.
	pub(crate) fn new(data: &'a [u8], start: usize) -> Self {
		BitReader { data, pos: start, buf: 0, n: 0 }
	}

	/// Make `buf` hold at least `want` bits (at most 56), if there are that many left.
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

	/// Skip to the next byte boundary, and give back the whole bytes read ahead, so the next
	/// unread byte is at `pos`.
	pub(crate) fn align(&mut self) {
		self.pos -= (self.n / 8) as usize;
		self.buf = 0;
		self.n = 0;
	}

	/// The position just past the input read so far, a byte partly read counting as read.
	pub(crate) fn used(&self) -> usize {
		self.pos - (self.n / 8) as usize
	}

	/// The error for input that ends too soon.
	pub(crate) fn cut_short(&self) -> Error {
		Error::CutShort { len: self.data.len() }
	}

	/// Whole bytes; the reader must be aligned.
	pub(crate) fn take(&mut self, len: usize) -> Result<&'a [u8]> {
		debug_assert_eq!(self.n, 0);
		let bytes = self.data.get(self.pos..self.pos + len).ok_or_else(|| self.cut_short())?;
		self.pos += len;
		Ok(bytes)
	}

	/// Up to `len` whole bytes, fewer when the data ends first; the reader must be aligned.
	pub(crate) fn take_up_to(&mut self, len: usize) -> &'a [u8] {
		debug_assert_eq!(self.n, 0);
		let end = self.data.len().min(self.pos + len);
		let bytes = &self.data[self.pos.min(end)..end];
		self.pos += bytes.len();
		bytes
	}

	/// A 16-bit little-endian number from whole bytes; the reader must be aligned.
	pub(crate) fn u16_le(&mut self) -> Result<u16> {
		let b = self.take(2)?;
		Ok(u16::from_le_bytes([b[0], b[1]]))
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

	pub(crate) fn finish(mut self) -> Vec<u8> {
		self.align();
		self.out
	}
}
