//! gzip data (RFC 1952): deflate data with a header and a CRC-32 and length check, as `.gz`
//! files and HTTP's `Content-Encoding: gzip` use.

use crate::checksum::crc32;
use crate::deflate::{Level, deflate};
use crate::inflate::inflate_into;
use crate::{Check, Error, Fault, Result};

const MAGIC: [u8; 2] = [0x1F, 0x8B];
/// CM: the only compression method RFC 1952 defines.
const DEFLATE: u8 = 8;
const FHCRC: u8 = 0x02;
const FEXTRA: u8 = 0x04;
const FNAME: u8 = 0x08;
const FCOMMENT: u8 = 0x10;
const RESERVED: u8 = 0xE0;
/// OS: "unknown", the same on every platform.
const UNKNOWN_OS: u8 = 255;

/// Compress `data` into one gzip member, with no optional fields and no time, so the same
/// data always gives the same bytes.
pub fn compress(data: &[u8], level: Level) -> Vec<u8> {
	// ID1 ID2, CM, FLG (none), MTIME (0), XFL, OS.
	let mut out = vec![MAGIC[0], MAGIC[1], DEFLATE, 0, 0, 0, 0, 0, level.xfl(), UNKNOWN_OS];
	out.extend(deflate(data, level));
	out.extend(crc32(data).to_le_bytes());
	out.extend((data.len() as u32).to_le_bytes());
	out
}

/// Decompress gzip data, refusing to produce more than `max_len` bytes in all. Handles
/// several gzip members one after another (as `cat a.gz b.gz` makes) and checks each one's
/// CRC-32 and length. Anything after the last member that isn't another member is ignored.
pub fn decompress(data: &[u8], max_len: usize) -> Result<Vec<u8>> {
	let mut out = Vec::new();
	let mut pos = 0;
	loop {
		let body = skip_header(data, pos)?;
		let start = out.len();
		let end = inflate_into(data, body, &mut out, max_len, usize::MAX)?;
		let Some(trailer) = data.get(end..).and_then(|rest| rest.first_chunk::<8>()) else {
			return Err(Error::CutShort { len: data.len() });
		};
		let [c0, c1, c2, c3, l0, l1, l2, l3] = *trailer;
		let mismatch = |check, stored, computed| if stored == computed { Ok(()) } else { Err(Error::Mismatch { check, stored, computed }) };
		mismatch(Check::Crc32, u32::from_le_bytes([c0, c1, c2, c3]), crc32(&out[start..]))?;
		mismatch(Check::Length, u32::from_le_bytes([l0, l1, l2, l3]), (out.len() - start) as u32)?;
		pos = end + 8;
		if !data[pos..].starts_with(&MAGIC) {
			return Ok(out);
		}
	}
}

/// Check the header of the member at `start`, and give the position of what follows it.
fn skip_header(data: &[u8], start: usize) -> Result<usize> {
	let cut = || Error::CutShort { len: data.len() };
	let Some(&[m0, m1, cm, flags, ..]) = data.get(start..).and_then(|d| d.first_chunk::<10>()) else {
		return Err(cut());
	};
	if [m0, m1] != MAGIC {
		return Err(Error::corrupt(start, Fault::NotGzip));
	}
	if cm != DEFLATE {
		return Err(Error::corrupt(start + 2, Fault::UnknownMethod));
	}
	if flags & RESERVED != 0 {
		return Err(Error::corrupt(start + 3, Fault::ReservedFlag));
	}
	let mut pos = start + 10;
	if flags & FEXTRA != 0 {
		let len = data.get(pos..pos + 2).ok_or_else(cut)?;
		pos += 2 + u16::from_le_bytes([len[0], len[1]]) as usize;
	}
	for flag in [FNAME, FCOMMENT] {
		if flags & flag != 0 {
			let end = data.get(pos..).and_then(|d| d.iter().position(|&b| b == 0)).ok_or_else(cut)?;
			pos += end + 1;
		}
	}
	if flags & FHCRC != 0 {
		let sum = data.get(pos..pos + 2).ok_or_else(cut)?;
		let stored = u16::from_le_bytes([sum[0], sum[1]]);
		let computed = crc32(&data[start..pos]) as u16;
		if stored != computed {
			return Err(Error::Mismatch { check: Check::HeaderCrc, stored: stored.into(), computed: computed.into() });
		}
		pos += 2;
	}
	if pos > data.len() {
		return Err(cut());
	}
	Ok(pos)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::deflate::MAX_DISTANCE;
	use crate::plain::repeat_after;

	#[test]
	fn level_zero_stores_inside_the_wrapper() {
		let data: Vec<u8> = (0..150_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
		// Three stored blocks of 5 header bytes each, a 10-byte header, and the CRC-32 and length.
		assert_eq!(compress(&data, Level::new(0).unwrap()).len(), data.len() + 3 * 5 + 10 + 8);
	}

	#[test]
	fn round_trips() {
		for level in crate::deflate::every_level() {
			for data in [&b""[..], b"x", &b"hello ".repeat(5000)] {
				assert_eq!(decompress(&compress(data, level), data.len()).as_deref(), Ok(data));
			}
		}
	}

	#[test]
	fn reads_every_header_field() {
		// Extra field, file name, comment and header checksum all present.
		let mut gz = vec![0x1F, 0x8B, 8, FEXTRA | FNAME | FCOMMENT | FHCRC, 1, 2, 3, 4, 0, 3];
		gz.extend([3, 0, b'a', b'b', b'c']);
		gz.extend(b"notes.txt\0");
		gz.extend(b"a comment\0");
		gz.extend((crc32(&gz) as u16).to_le_bytes());
		let body = compress(b"hello", Level::DEFAULT);
		gz.extend(&body[10..]);
		assert_eq!(decompress(&gz, 100).unwrap(), b"hello");
		// A wrong header checksum is caught.
		let at = gz.len() - (body.len() - 10) - 2;
		gz[at] ^= 1;
		assert!(matches!(decompress(&gz, 100), Err(Error::Mismatch { check: Check::HeaderCrc, .. })));
	}

	#[test]
	fn headers_say_the_level_by_rfc_1952s_meanings() {
		// XFL: 4 for the quickest levels, 2 for the smallest, 0 otherwise. No flags, no time,
		// operating system 255 (unknown).
		let xfls = [(-1, 0), (0, 4), (1, 4), (2, 0), (5, 0), (8, 0), (9, 2)];
		for (n, xfl) in xfls {
			let gz = compress(b"some data", Level::new(n).unwrap());
			assert_eq!(gz[..10], [0x1F, 0x8B, DEFLATE, 0, 0, 0, 0, 0, xfl, 255], "level {n}");
		}
	}

	#[test]
	fn reads_members_one_after_another() {
		let mut gz = compress(b"hello ", Level::new(1).unwrap());
		gz.extend(compress(b"world", Level::new(9).unwrap()));
		assert_eq!(decompress(&gz, 100).unwrap(), b"hello world");
		// The limit counts every member together.
		assert_eq!(decompress(&gz, 8), Err(Error::TooLarge { limit: 8 }));
		// Something that isn't another member is ignored.
		gz.extend([0, 0, 0]);
		assert_eq!(decompress(&gz, 100).unwrap(), b"hello world");
	}

	/// A member that says its deflate data `body` decompresses to `contents`.
	fn member(body: &[u8], contents: &[u8]) -> Vec<u8> {
		[&compress(b"", Level::DEFAULT)[..10], body, &crc32(contents).to_le_bytes(), &(contents.len() as u32).to_le_bytes()].concat()
	}

	/// What `literals` are and what a repeat of 3 bytes from `distance` back adds, after `before`.
	fn with_repeat(before: &[u8], literals: &[u8], distance: usize) -> Vec<u8> {
		let mut all = [before, literals].concat();
		for _ in 0..3 {
			all.push(all[all.len() - distance]);
		}
		all.split_off(before.len())
	}

	/// What may come before a member: a few bytes, and more than a window, each also with an empty
	/// member after it.
	fn earlier_members() -> Vec<(Vec<u8>, Vec<u8>)> {
		let long: Vec<u8> = (0..70_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
		let mut earlier = Vec::new();
		for before in [b"abcdef".to_vec(), long] {
			let gz = compress(&before, Level::DEFAULT);
			earlier.push(([&gz[..], &compress(b"", Level::DEFAULT)].concat(), before.clone()));
			earlier.push((gz, before));
		}
		earlier
	}

	/// What follows the last member decides whether its symbols are decoded near the input's end.
	const AFTER: [usize; 4] = [0, 1, 8, 40];

	#[test]
	fn a_member_cannot_repeat_the_one_before() {
		for (earlier, before) in earlier_members() {
			for literals in [&b""[..], b"xy", &[b'z'; 300]] {
				for distance in [literals.len() + 1, (literals.len() + before.len()).min(MAX_DISTANCE)] {
					// All but the distance is right: the checksum and length are those of the repeat.
					let last = member(&repeat_after(literals, distance), &with_repeat(&before, literals, distance));
					let Err(Error::Corrupt { offset, fault: Fault::DistanceBeforeStart }) = decompress(&last, 1 << 20) else {
						panic!("{distance} back after {} bytes, in the only member", literals.len());
					};
					for after in AFTER {
						let gz = [&earlier[..], &last, &vec![0; after]].concat();
						assert_eq!(
							decompress(&gz, 1 << 20).map(|out| out.len()),
							Err(Error::corrupt(earlier.len() + offset, Fault::DistanceBeforeStart)),
							"{distance} back after {} bytes, {} bytes before the member, {after} after it",
							literals.len(),
							before.len()
						);
					}
				}
			}
		}
	}

	#[test]
	fn a_member_can_repeat_from_its_own_start() {
		for (earlier, before) in earlier_members() {
			for len in [1, 2, 300, MAX_DISTANCE] {
				let literals: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
				let contents = with_repeat(b"", &literals, len);
				let expected = [&before[..], &contents].concat();
				for after in AFTER {
					let gz = [&earlier[..], &member(&repeat_after(&literals, len), &contents), &vec![0; after]].concat();
					for max_len in [expected.len(), 1 << 20] {
						assert!(decompress(&gz, max_len).as_ref() == Ok(&expected), "{len} back, {} bytes before the member, {after} after it", before.len());
					}
					let max_len = expected.len() - 1;
					assert_eq!(decompress(&gz, max_len), Err(Error::TooLarge { limit: max_len }));
				}
			}
		}
	}

	#[test]
	fn rejects_bad_data() {
		let gz = compress(b"hello hello hello", Level::DEFAULT);
		let n = gz.len();
		assert_eq!(decompress(&gz[..n - 1], 100), Err(Error::CutShort { len: n - 1 }), "cut-off length");
		assert_eq!(decompress(&gz[..5], 100), Err(Error::CutShort { len: 5 }), "cut-off header");
		assert_eq!(decompress(&[], 100), Err(Error::CutShort { len: 0 }));
		let flip = |i: usize| {
			let mut g = gz.clone();
			g[i] ^= 0x01;
			decompress(&g, 100)
		};
		assert_eq!(flip(0), Err(Error::corrupt(0, Fault::NotGzip)));
		assert_eq!(flip(2), Err(Error::corrupt(2, Fault::UnknownMethod)));
		assert!(matches!(flip(n - 8), Err(Error::Mismatch { check: Check::Crc32, .. })));
		assert_eq!(flip(n - 4), Err(Error::Mismatch { check: Check::Length, stored: 16, computed: 17 }));
		let mut reserved = gz.clone();
		reserved[3] = 0x20;
		assert_eq!(decompress(&reserved, 100), Err(Error::corrupt(3, Fault::ReservedFlag)));
	}
}
