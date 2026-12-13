//! zlib streams (RFC 1950): deflate data with a two-byte header and an Adler-32 checksum,
//! as PNG stores its pixels.

use crate::checksum::adler32;
use crate::deflate::{Compression, deflate, inflate_into};
use crate::{Check, Error, Fault, Result, Unsupported};

/// CMF and FLG.
const HEADER_LEN: usize = 2;
/// CM: deflate, the only method RFC 1950 defines.
const DEFLATE: u8 = 8;
/// CINFO of a 32 KiB window, the largest RFC 1950 allows.
const MAX_CINFO: u8 = 7;
/// The FLG bit that says a preset dictionary is needed.
const FDICT: u8 = 0x20;

/// Compress `data` into a zlib stream.
pub fn compress(data: &[u8], level: Compression) -> Vec<u8> {
	// CMF 0x78: deflate with a 32 KiB window. FLG holds the level hint in its top two bits,
	// and its low five bits make the pair a multiple of 31.
	const CMF: u8 = 0x78;
	let hint = level.zlib_hint() << 6;
	let flg = hint + (31 - (u16::from(CMF) << 8 | u16::from(hint)) % 31) as u8 % 31;
	let mut out = vec![CMF, flg];
	out.extend(deflate(data, level));
	out.extend(adler32(data).to_be_bytes());
	out
}

/// Decompress a zlib stream, refusing to produce more than `max_len` bytes. Checks the
/// header and the Adler-32 checksum; bytes after the stream are ignored.
pub fn decompress(data: &[u8], max_len: usize) -> Result<Vec<u8>> {
	decompress_counted(data, max_len).map(|(out, _)| out)
}

/// Like [`decompress`], also giving how many input bytes the whole stream took up, header
/// and checksum included, so a caller can find what follows it. Git's packs need this: they
/// record each object's size uncompressed, but not where its zlib stream ends.
pub fn decompress_counted(data: &[u8], max_len: usize) -> Result<(Vec<u8>, usize)> {
	check_header(data)?;
	let mut out = Vec::new();
	let end = inflate_into(data, HEADER_LEN, &mut out, max_len, usize::MAX)?;
	let Some(sum) = data.get(end..).and_then(|rest| rest.first_chunk::<4>()) else {
		return Err(Error::CutShort { len: data.len() });
	};
	let (stored, computed) = (u32::from_be_bytes(*sum), adler32(&out));
	if stored != computed {
		return Err(Error::Mismatch { check: Check::Adler32, stored, computed });
	}
	Ok((out, end + 4))
}

/// At least the first `want` bytes of a zlib stream (all of them, if there are fewer),
/// decompressing no further: enough to read a header at the start of a large stream, as git
/// reads a delta's sizes. Checks the header but not the checksum, which it doesn't reach.
pub fn decompress_prefix(data: &[u8], want: usize, max_len: usize) -> Result<Vec<u8>> {
	check_header(data)?;
	let mut out = Vec::new();
	inflate_into(data, HEADER_LEN, &mut out, max_len, want)?;
	Ok(out)
}

/// That `data` starts with a zlib header this can decompress.
fn check_header(data: &[u8]) -> Result<()> {
	let [cmf, flg, ..] = *data else {
		return Err(Error::CutShort { len: data.len() });
	};
	if cmf & 0x0F != DEFLATE {
		return Err(Error::corrupt(0, Fault::UnknownMethod));
	}
	if cmf >> 4 > MAX_CINFO {
		return Err(Error::corrupt(0, Fault::WindowTooLarge));
	}
	if (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 {
		return Err(Error::corrupt(1, Fault::HeaderCheck));
	}
	if flg & FDICT != 0 {
		return Err(Error::Unsupported(Unsupported::PresetDictionary));
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn round_trips() {
		for level in crate::deflate::every_level() {
			for data in [&b""[..], b"x", &b"hello ".repeat(5000)] {
				assert_eq!(decompress(&compress(data, level), data.len()).as_deref(), Ok(data));
			}
		}
	}

	#[test]
	fn decompresses_just_a_prefix() {
		let data: Vec<u8> = (0..200_000u32).flat_map(|i| (i % 251).to_le_bytes()).collect();
		for level in crate::deflate::every_level() {
			let z = compress(&data, level);
			for want in [0, 1, 20, 70_000] {
				let start = decompress_prefix(&z, want, data.len()).unwrap();
				assert!(start.len() >= want && data.starts_with(&start), "level {level:?}, want {want}");
			}
			assert_eq!(decompress_prefix(&z, usize::MAX, data.len()).unwrap(), data, "all of it");
			// It stops before the end, so a cut-short stream still gives its start.
			assert!(decompress_prefix(&z[..z.len() / 2], 20, data.len()).unwrap().len() >= 20);
		}
		assert!(decompress_prefix(b"not zlib", 1, 10).is_err());
	}

	#[test]
	fn reads_what_zlib_wrote() {
		// zlib.compress(b"hello") from zlib itself.
		let z = [0x78, 0x9C, 0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00, 0x06, 0x2C, 0x02, 0x15];
		assert_eq!(decompress(&z, 100).unwrap(), b"hello");
	}

	#[test]
	fn rejects_bad_streams() {
		let z = compress(b"hello hello hello", Compression::Default);
		let n = z.len();
		assert_eq!(decompress(&z[..n - 1], 100), Err(Error::CutShort { len: n - 1 }), "cut-off checksum");
		assert_eq!(decompress(&z[..n - 4], 100), Err(Error::CutShort { len: n - 4 }), "no checksum");
		assert_eq!(decompress(&z[..4], 100), Err(Error::CutShort { len: 4 }), "cut-off data");
		let mut bad_sum = z.clone();
		*bad_sum.last_mut().unwrap() ^= 1;
		let computed = adler32(b"hello hello hello");
		assert_eq!(decompress(&bad_sum, 100), Err(Error::Mismatch { check: Check::Adler32, stored: computed ^ 1, computed }));
		assert_eq!(decompress(&[0x78, 0x9D, 0x03, 0x00], 100), Err(Error::corrupt(1, Fault::HeaderCheck)));
		assert_eq!(decompress(&[0x79, 0x9C], 100), Err(Error::corrupt(0, Fault::UnknownMethod)));
		assert_eq!(decompress(&[0x78, 0xBB, 0, 0, 0, 1], 100), Err(Error::Unsupported(Unsupported::PresetDictionary)));
		assert_eq!(decompress(&[], 100), Err(Error::CutShort { len: 0 }));
		assert_eq!(decompress(&[0x78], 100), Err(Error::CutShort { len: 1 }));
	}

	#[test]
	fn cut_anywhere_is_an_error() {
		let data: Vec<u8> = (0..20_000u32).flat_map(|i| format!("{} ", i % 300).into_bytes()).collect();
		for level in [Compression::Level(0), Compression::Level(1), Compression::Default, Compression::Level(9)] {
			let z = compress(&data, level);
			for end in 0..z.len() {
				match decompress(&z[..end], data.len()) {
					Err(Error::CutShort { len }) => assert_eq!(len, end),
					Err(Error::Corrupt { .. }) => {}
					other => panic!("{level:?} cut to {end}: {other:?}"),
				}
			}
		}
	}

	#[test]
	fn stops_at_the_limit() {
		let z = compress(&vec![0; 1 << 20], Compression::Default);
		assert_eq!(decompress(&z, 1000), Err(Error::TooLarge { limit: 1000 }));
		assert_eq!(decompress(&z, 1 << 20).map(|v| v.len()), Ok(1 << 20));
	}

	#[test]
	fn counts_the_whole_stream() {
		// Two streams back to back, as objects sit in a git pack.
		let a = compress(b"first object", Compression::Level(1));
		let b = compress(&b"second ".repeat(100), Compression::Level(9));
		let both = [&a[..], &b[..]].concat();
		let (out, used) = decompress_counted(&both, 100).unwrap();
		assert_eq!((&out[..], used), (&b"first object"[..], a.len()));
		assert_eq!(decompress_counted(&both[used..], 700).unwrap(), (b"second ".repeat(100), b.len()));
	}

	#[test]
	fn headers_carry_zlibs_level_hints() {
		// zlib writes these first two bytes at levels 0 to 9.
		let zlib = [0x01, 0x01, 0x5E, 0x5E, 0x5E, 0x5E, 0x9C, 0xDA, 0xDA, 0xDA];
		for (n, flg) in zlib.into_iter().enumerate() {
			assert_eq!(compress(b"", Compression::Level(n as u8))[..2], [0x78, flg], "level {n}");
		}
		assert_eq!(compress(b"", Compression::Fast)[1], 0x01);
		assert_eq!(compress(b"", Compression::Default)[1], 0x9C);
		assert_eq!(compress(b"", Compression::Best)[1], 0xDA);
	}
}
