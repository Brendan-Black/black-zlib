//! zlib streams (RFC 1950): deflate data with a two-byte header and an Adler-32 checksum,
//! as PNG stores its pixels.

use std::fmt;

use crate::bits::{BitReader, Held};
use crate::checksum::{adler32, adler32_update};
use crate::deflate::{Deflater, Level, MAX_DISTANCE, deflate};
use crate::inflate::{Bounds, FIRST_RESERVE, Inflater, Stopped, inflate_into};
use crate::output::Output;
use crate::{Check, Error, Fault, Result, Unsupported};

/// CMF and FLG.
const HEADER_LEN: usize = 2;
/// CM: deflate, the only method RFC 1950 defines.
const DEFLATE: u8 = 8;
/// CINFO of a 32 KiB window, the largest RFC 1950 allows.
const MAX_CINFO: u8 = 7;
/// The FLG bit that says a preset dictionary is needed.
const FDICT: u8 = 0x20;

/// CMF: deflate with a 32 KiB window. FLG: FLEVEL in its top two bits, no dictionary, and
/// FCHECK in its low five bits, which make CMF × 256 + FLG a multiple of 31.
fn header(level: Level) -> [u8; HEADER_LEN] {
	const CMF: u8 = MAX_CINFO << 4 | DEFLATE;
	let flevel = level.flevel() << 6;
	let flg = flevel + (31 - (u16::from(CMF) << 8 | u16::from(flevel)) % 31) as u8 % 31;
	[CMF, flg]
}

/// Compress `data` into a zlib stream.
pub fn compress(data: &[u8], level: Level) -> Vec<u8> {
	let mut out = header(level).to_vec();
	out.extend(deflate(data, level));
	out.extend(adler32(data).to_be_bytes());
	out
}

/// Makes a zlib stream from data that comes a piece at a time. However the data is cut into
/// pieces, the stream is byte for byte what [`compress`] makes of it whole.
///
/// Holds at most a few hundred kilobytes of the data, whatever its size.
///
/// ```
/// use black_zlib::{Level, zlib};
///
/// let mut stream = Vec::new();
/// let mut compressor = zlib::Compressor::new(Level::DEFAULT);
/// for piece in [&b"hello "[..], b"hello ", b"hello"] {
///     compressor.feed(piece, &mut stream);
/// }
/// compressor.finish(&mut stream);
/// assert_eq!(stream, zlib::compress(b"hello hello hello", Level::DEFAULT));
/// ```
pub struct Compressor {
	deflater: Deflater,
	/// Of the data so far.
	adler: u32,
}

impl Compressor {
	pub fn new(level: Level) -> Compressor {
		Compressor { deflater: Deflater::new(level, &header(level)), adler: adler32(&[]) }
	}

	/// Take in the next `data`, appending to `out` the part of the stream that is ready, which may
	/// be none of it: blocks are written whole.
	pub fn feed(&mut self, data: &[u8], out: &mut Vec<u8>) {
		self.adler = adler32_update(self.adler, data);
		self.deflater.feed(data, out);
	}

	/// End the data, appending the rest of the stream to `out`.
	pub fn finish(self, out: &mut Vec<u8>) {
		self.deflater.finish(out);
		out.extend(self.adler.to_be_bytes());
	}
}

impl fmt::Debug for Compressor {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("Compressor").finish_non_exhaustive()
	}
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

/// How far back a repeat may reach: what must be kept of the output already given.
const WINDOW: usize = MAX_DISTANCE;
/// About the most output one [`Decompressor::feed`] gives: it may pass this by one repeat.
const OUTPUT_PIECE: usize = 1 << 16;

/// Decompresses a zlib stream that comes a piece at a time, giving its output a piece at a time.
///
/// However the stream is cut into pieces, the output, the count of input used, and any error are
/// those of [`decompress_counted`] on the whole. An error comes only after all the output before
/// the damage. Memory stays under 200 KiB or so whatever the stream holds: a piece of input that
/// expands to more is taken in several calls.
///
/// ```
/// use black_zlib::{Level, zlib, zlib::Status};
///
/// let mut arriving = zlib::compress(b"hello hello hello", Level::DEFAULT);
/// arriving.extend(b"what follows");
/// let mut data = Vec::new();
/// let mut decompressor = zlib::Decompressor::new(1 << 20);
/// let mut pieces = arriving.chunks(10);
/// let mut input = pieces.next().unwrap_or_default();
/// let rest = loop {
///     let piece = decompressor.feed(input)?;
///     data.extend_from_slice(piece.output);
///     input = &input[piece.used..];
///     match piece.status {
///         Status::HasMore => {}
///         Status::NeedsInput => match pieces.next() {
///             Some(next) => input = next,
///             None => decompressor.finish()?,
///         },
///         Status::Ended => break input,
///     }
/// };
/// assert_eq!(data, b"hello hello hello");
/// assert!(b"what follows".starts_with(rest));
/// # Ok::<(), black_zlib::Error>(())
/// ```
pub struct Decompressor {
	phase: Phase,
	inflater: Inflater,
	/// Bits of the stream taken and not yet read.
	held: Held,
	/// How many bytes of the stream have been taken.
	taken: usize,
	/// The last of the output: at least [`WINDOW`] bytes of it, if there were as many.
	out: Output,
	/// How much output came before `out`.
	dropped: usize,
	/// Of the output so far.
	adler: u32,
	max_len: usize,
	/// Damage already met: every call from then on gives it.
	failed: Option<Error>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
	Header,
	Body,
	Checksum,
	Ended,
}

/// What one [`Decompressor::feed`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
	/// The stream's next output; may be empty.
	pub output: &'a [u8],
	/// How many bytes of the input given were used.
	pub used: usize,
	pub status: Status,
}

/// What a [`Decompressor`] can do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
	/// All the input given was used, and the stream goes on: feed what comes next, or say that
	/// nothing does with [`Decompressor::finish`].
	NeedsInput,
	/// There is more to come from the input already given: feed the part not used, even when that
	/// is nothing.
	HasMore,
	/// The stream ended, checksum and all, and the checksum matched. Input not used follows it.
	Ended,
}

impl Decompressor {
	/// A decompressor for one stream, refusing to produce more than `max_len` bytes in all.
	pub fn new(max_len: usize) -> Decompressor {
		Decompressor {
			phase: Phase::Header,
			inflater: Inflater::new(),
			held: Held::default(),
			taken: 0,
			out: Output::after(Vec::new()),
			dropped: 0,
			adler: adler32(&[]),
			max_len,
			failed: None,
		}
	}

	/// Decompress what `input`, the stream's next bytes, holds. After an error, every call gives
	/// the same one.
	pub fn feed(&mut self, input: &[u8]) -> Result<Piece<'_>> {
		if let Some(error) = &self.failed {
			return Err(error.clone());
		}
		if self.out.len() > WINDOW + OUTPUT_PIECE {
			let old = self.out.len() - WINDOW;
			self.out.keep_last(WINDOW);
			self.dropped += old;
		}
		let start = self.out.len();
		let mut r = BitReader::resume(input, self.taken, self.held);
		let advanced = self.advance(&mut r);
		let (held, used) = if matches!(advanced, Err(Error::CutShort { .. })) { r.suspend_for_more() } else { r.suspend() };
		self.held = held;
		self.taken += used;
		let status = match advanced {
			Ok(status) => status,
			Err(Error::CutShort { .. }) => Status::NeedsInput,
			Err(error) => {
				self.failed = Some(error.clone());
				if self.out.len() == start {
					return Err(error);
				}
				Status::HasMore
			}
		};
		Ok(Piece { output: &self.out.written()[start..], used, status })
	}

	/// Say that the input is over: [`Error::CutShort`] unless the stream ended.
	pub fn finish(&self) -> Result<()> {
		match (&self.failed, self.phase) {
			(Some(error), _) => Err(error.clone()),
			(None, Phase::Ended) => Ok(()),
			(None, _) => Err(Error::CutShort { len: self.taken }),
		}
	}

	/// How many bytes of the stream have been used in all: once it has ended, its length. After an
	/// error, what it took to find the damage, so that the next byte is the first not looked at.
	pub fn used(&self) -> usize {
		self.taken
	}

	/// Go on from where the last input stopped. [`Error::CutShort`] means this one ran out.
	fn advance(&mut self, r: &mut BitReader) -> Result<Status> {
		loop {
			match self.phase {
				Phase::Header => {
					let bytes = r.step(|r| Ok([r.bits(8)? as u8, r.bits(8)? as u8]))?;
					check_header(&bytes)?;
					self.out.reserve(self.max_len.min(FIRST_RESERVE));
					self.phase = Phase::Body;
				}
				Phase::Body => {
					let start = self.out.len();
					let bounds = Bounds { max_len: self.max_len - self.dropped, stop: start + OUTPUT_PIECE };
					let ran = self.inflater.run(r, &mut self.out, bounds);
					self.adler = adler32_update(self.adler, &self.out.written()[start..]);
					match ran {
						Ok(Stopped::Full) => return Ok(Status::HasMore),
						Ok(Stopped::Ended) => {
							r.align();
							self.phase = Phase::Checksum;
						}
						Err(Error::TooLarge { .. }) => return Err(Error::TooLarge { limit: self.max_len }),
						Err(error) => return Err(error),
					}
				}
				Phase::Checksum => {
					// Big-endian, though bits are read from the low end.
					let stored = r.bits(32)?.swap_bytes();
					if stored != self.adler {
						return Err(Error::Mismatch { check: Check::Adler32, stored, computed: self.adler });
					}
					self.phase = Phase::Ended;
				}
				Phase::Ended => return Ok(Status::Ended),
			}
		}
	}
}

impl fmt::Debug for Decompressor {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("Decompressor").field("used", &self.taken).field("max_len", &self.max_len).field("failed", &self.failed).finish_non_exhaustive()
	}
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
	use crate::plain::repeat_after;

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
	fn a_repeat_reaches_back_to_the_start_and_no_further() {
		for literals in [&b""[..], b"x", b"xy", &[b'z'; 300]] {
			let expected = literals.iter().copied().cycle().take(literals.len() + 3).collect::<Vec<u8>>();
			let checksum = adler32(&expected).to_be_bytes();
			let stream = |distance| [&header(Level::DEFAULT)[..], &repeat_after(literals, distance), &checksum].concat();
			for size in [1, usize::MAX] {
				let fed = |stream: &[u8]| {
					let mut decompressor = Decompressor::new(1 << 20);
					let mut out = Vec::new();
					for mut input in stream.chunks(size) {
						loop {
							let piece = decompressor.feed(input)?;
							out.extend_from_slice(piece.output);
							input = &input[piece.used..];
							if piece.status != Status::HasMore {
								break;
							}
						}
					}
					decompressor.finish().map(|()| out)
				};
				let too_far = stream(literals.len() + 1);
				let error = fed(&too_far);
				assert!(matches!(error, Err(Error::Corrupt { fault: Fault::DistanceBeforeStart, .. })), "{} bytes, in pieces of {size}", literals.len());
				assert_eq!(decompress(&too_far, 1 << 20), error);
				if !literals.is_empty() {
					assert_eq!(fed(&stream(literals.len())).as_ref(), Ok(&expected), "{} bytes, in pieces of {size}", literals.len());
				}
			}
		}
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
