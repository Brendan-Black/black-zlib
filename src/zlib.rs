//! zlib streams (RFC 1950): deflate data with a two-byte header and an Adler-32 checksum,
//! as PNG stores its pixels.

use crate::checksum::adler32;
use crate::deflate::{Level, deflate, inflate_into};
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
pub fn compress(data: &[u8], level: Level) -> Vec<u8> {
	// CMF: deflate with a 32 KiB window. FLG: FLEVEL in its top two bits, no dictionary, and
	// FCHECK in its low five bits, which make CMF × 256 + FLG a multiple of 31.
	const CMF: u8 = MAX_CINFO << 4 | DEFLATE;
	let flevel = level.flevel() << 6;
	let flg = flevel + (31 - (u16::from(CMF) << 8 | u16::from(flevel)) % 31) as u8 % 31;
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
/// reads a delta's sizes. Checks the header but not the checksum, which it doesn't reach. A
/// stream cut short after enough output still gives its prefix, whatever kind of block the cut
/// falls in; only a cut before `want` bytes is [`Error::CutShort`].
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
	fn level_zero_stores_inside_the_wrapper() {
		let data: Vec<u8> = (0..150_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
		// Three stored blocks of 5 header bytes each, a 2-byte header and a 4-byte Adler-32.
		assert_eq!(compress(&data, Level::new(0).unwrap()).len(), data.len() + 3 * 5 + 2 + 4);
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
	fn a_prefix_comes_from_a_stored_block_cut_short() {
		let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
		let stored = compress(&data, Level::new(0).unwrap());
		// An empty fixed-Huffman block, not final, then the same stored block: the zlib header, the
		// three block-type bits and seven of end-of-block, then the stored block's three bits.
		let mut after_huffman = vec![0x78, 0x01, 0x02, 0x04];
		after_huffman.extend_from_slice(&stored[3..]);
		assert_eq!(decompress(&after_huffman, data.len()).unwrap(), data);
		for (name, z, before_data) in [("stored", &stored, 2 + 5), ("after a Huffman block", &after_huffman, 4 + 4)] {
			for cut in 0..=z.len() {
				let prefix = decompress_prefix(&z[..cut], 10, data.len());
				if cut >= before_data + 10 {
					let prefix = prefix.unwrap_or_else(|error| panic!("{name}, cut at {cut}: {error}"));
					assert!(prefix.len() >= 10 && data.starts_with(&prefix), "{name}, cut at {cut}");
				} else {
					assert_eq!(prefix, Err(Error::CutShort { len: cut }), "{name}, cut at {cut}");
				}
				if cut < z.len() {
					assert_eq!(decompress(&z[..cut], data.len()), Err(Error::CutShort { len: cut }), "{name}, whole, cut at {cut}");
				}
			}
		}
	}

	#[test]
	fn reads_what_zlib_wrote() {
		// zlib.compress(b"hello") from zlib itself.
		let z = [0x78, 0x9C, 0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00, 0x06, 0x2C, 0x02, 0x15];
		assert_eq!(decompress(&z, 100).unwrap(), b"hello");
	}

	#[test]
	fn rejects_bad_streams() {
		let z = compress(b"hello hello hello", Level::DEFAULT);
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
		for level in [Level::new(0).unwrap(), Level::new(1).unwrap(), Level::DEFAULT, Level::new(9).unwrap()] {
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
		let z = compress(&vec![0; 1 << 20], Level::DEFAULT);
		assert_eq!(decompress(&z, 1000), Err(Error::TooLarge { limit: 1000 }));
		assert_eq!(decompress(&z, 1 << 20).map(|v| v.len()), Ok(1 << 20));
	}

	#[test]
	fn counts_the_whole_stream() {
		// Two streams back to back, as objects sit in a git pack.
		let a = compress(b"first object", Level::new(1).unwrap());
		let b = compress(&b"second ".repeat(100), Level::new(9).unwrap());
		let both = [&a[..], &b[..]].concat();
		let (out, used) = decompress_counted(&both, 100).unwrap();
		assert_eq!((&out[..], used), (&b"first object"[..], a.len()));
		assert_eq!(decompress_counted(&both[used..], 700).unwrap(), (b"second ".repeat(100), b.len()));
	}

	#[test]
	fn headers_say_the_level_by_rfc_1950s_meanings() {
		// FLEVEL: 0 quickest, 1 fast, 2 default, 3 smallest.
		let flevels = [(-1, 2), (0, 0), (1, 0), (2, 1), (3, 1), (4, 1), (5, 1), (6, 2), (7, 2), (8, 2), (9, 3)];
		for (n, flevel) in flevels {
			let z = compress(b"some data", Level::new(n).unwrap());
			let (cmf, flg) = (z[0], z[1]);
			assert_eq!(cmf, 0x78, "level {n}: deflate, 32 KiB window");
			assert_eq!((u16::from(cmf) << 8 | u16::from(flg)) % 31, 0, "level {n}: FCHECK");
			assert_eq!(flg & FDICT, 0, "level {n}: no dictionary");
			assert_eq!(flg >> 6, flevel, "level {n}: FLEVEL");
		}
	}

	#[test]
	fn reads_every_flevel_and_window() {
		let data = b"hello hello hello hello\n".repeat(50);
		let body = &compress(&data, Level::DEFAULT)[2..];
		for cinfo in 0..16u8 {
			for flevel in 0..4u8 {
				let cmf = cinfo << 4 | DEFLATE;
				let top = flevel << 6;
				let flg = top + (31 - (u16::from(cmf) << 8 | u16::from(top)) % 31) as u8 % 31;
				let z = [&[cmf, flg][..], body].concat();
				let got = decompress(&z, data.len());
				if cinfo <= MAX_CINFO {
					assert_eq!(got.as_ref(), Ok(&data), "CINFO {cinfo}, FLEVEL {flevel}");
				} else {
					assert_eq!(got, Err(Error::corrupt(0, Fault::WindowTooLarge)), "CINFO {cinfo}");
				}
			}
		}
	}
}
