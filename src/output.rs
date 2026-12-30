//! Where decompressed bytes go: a vector filled ahead with zeros, so that a byte or a repeat is
//! written in place instead of pushed.

/// The least and the most that is filled ahead at once. The least is small enough to cost a short
/// stream little when the size it may have is only a bound; the most still fits a processor's
/// nearest cache.
const FEWEST_AHEAD: usize = 1 << 11;
const MOST_AHEAD: usize = 1 << 14;
/// How many bytes a repeat is copied by.
const STEP: usize = 16;

/// One deflate stream's output so far, and the room after it. Lengths and positions count from the
/// stream's own start, so that no repeat reaches what was in the vector before.
pub(crate) struct Output {
	/// What was there before, the output, then bytes of no meaning to be overwritten.
	bytes: Vec<u8>,
	/// Where the output starts in `bytes`.
	start: usize,
	len: usize,
}

impl Output {
	/// Put a stream's output after what `bytes` hold, which stays as it is.
	pub(crate) fn after(bytes: Vec<u8>) -> Output {
		Output { start: bytes.len(), len: 0, bytes }
	}

	/// What was there before, and the output after it.
	pub(crate) fn into_bytes(self) -> Vec<u8> {
		let mut bytes = self.bytes;
		bytes.truncate(self.start + self.len);
		bytes
	}

	pub(crate) fn len(&self) -> usize {
		self.len
	}

	pub(crate) fn written(&self) -> &[u8] {
		&self.bytes[self.start..][..self.len]
	}

	pub(crate) fn reserve(&mut self, more: usize) {
		self.bytes.reserve(more);
	}

	/// Make room for at least `more` bytes, or for as many as `limit` bytes of output leave.
	#[inline]
	pub(crate) fn make_room(&mut self, more: usize, limit: usize) {
		let filled = self.bytes.len() - self.start;
		if filled < limit && filled - self.len < more {
			let ahead = self.len.clamp(FEWEST_AHEAD, MOST_AHEAD).max(more);
			self.bytes.resize(self.start + limit.min(filled.saturating_add(ahead)), 0);
		}
	}

	/// The output with its room, and the output's length, to write in place.
	#[inline]
	pub(crate) fn parts(&mut self) -> (&mut [u8], &mut usize) {
		(&mut self.bytes[self.start..], &mut self.len)
	}

	/// Append `more`, whether or not there is room for it.
	pub(crate) fn extend(&mut self, more: &[u8]) {
		let room = &mut self.bytes[self.start + self.len..];
		let (fits, rest) = more.split_at(room.len().min(more.len()));
		room[..fits.len()].copy_from_slice(fits);
		self.bytes.extend_from_slice(rest);
		self.len += more.len();
	}

	/// Drop all but the last `kept` bytes.
	pub(crate) fn keep_last(&mut self, kept: usize) {
		let end = self.start + self.len;
		self.bytes.copy_within(end - kept..end, self.start);
		self.len = kept;
	}
}

/// Write at `at` the `len` bytes that start `distance` before it, those this writes included.
/// There must be room for them; what follows them there may be overwritten too.
#[inline(always)]
pub(crate) fn repeat(bytes: &mut [u8], at: usize, distance: usize, len: usize) {
	let end = at + len;
	if distance >= STEP && end + STEP <= bytes.len() {
		let mut to = at;
		while to < end {
			let from = to - distance;
			let step: [u8; STEP] = *bytes[from..].first_chunk().expect("it starts before the place written, which has room for as many");
			bytes[to..to + STEP].copy_from_slice(&step);
			to += STEP;
		}
	} else {
		repeat_exactly(bytes, at, distance, len);
	}
}

/// Like [`repeat`] for short distances and little room, touching nothing after the bytes.
fn repeat_exactly(bytes: &mut [u8], at: usize, distance: usize, len: usize) {
	let from = at - distance;
	if distance == 1 {
		let byte = bytes[from];
		bytes[at..at + len].fill(byte);
		return;
	}
	// The bytes from `from` on repeat every `distance`, so what is written so far doubles what
	// there is to copy.
	let mut done = 0;
	while done < len {
		let n = (distance + done).min(len - done);
		bytes.copy_within(from..from + n, at + done);
		done += n;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn repeats_of_every_length_near_and_far_with_little_room_and_much() {
		let start: Vec<u8> = (0..300u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
		for distance in (1..=40).chain([255, 256, 257, 258, 259, 300]) {
			for len in 3..=258 {
				let mut expected = start.clone();
				for _ in 0..len {
					expected.push(expected[expected.len() - distance]);
				}
				for room in (0..=2 * STEP).chain([300]) {
					let mut bytes = start.clone();
					bytes.resize(start.len() + len + room, 0);
					repeat(&mut bytes, start.len(), distance, len);
					assert!(bytes[..expected.len()] == expected, "{len} bytes from {distance} back, with room for {room} more");
				}
			}
		}
	}

	#[test]
	fn room_is_made_up_to_the_limit_and_filled_first() {
		let mut out = Output::after(b"before".to_vec());
		out.make_room(5, 4);
		assert_eq!(out.parts().0.len(), 4, "no more than the limit");
		out.extend(b"12");
		out.make_room(5, 3);
		assert_eq!(out.parts().0.len(), 4, "a lower limit takes nothing away");
		out.extend(b"345678");
		assert_eq!(out.written(), b"12345678", "past the room there was");
		out.make_room(258, usize::MAX);
		assert!(out.parts().0.len() >= 8 + 258);
		out.keep_last(3);
		assert_eq!(out.written(), b"678");
		assert_eq!(out.into_bytes(), b"before678", "what was there before stays");
	}
}
