//! The incremental zlib codec against the whole-buffer one: however the input is cut into
//! pieces, the output, the count of input used and any error are the same.

use black_zlib::{Error, Level, zlib};
use zlib::{Compressor, Decompressor, Status};

/// Deterministic noise (xorshift).
struct Noise(u64);

impl Noise {
	fn next(&mut self) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0
	}

	fn bytes(&mut self, len: usize) -> Vec<u8> {
		(0..len).map(|_| self.next() as u8).collect()
	}
}

/// How input is cut into pieces.
#[derive(Clone, Copy, Debug)]
enum Cut {
	Every(usize),
	/// Sizes from 0 to a limit, from this seed.
	Random(u64, usize),
}

impl Cut {
	fn pieces(self, data: &[u8]) -> Vec<&[u8]> {
		match self {
			Cut::Every(size) => data.chunks(size).collect(),
			Cut::Random(seed, most) => {
				let (mut noise, mut rest, mut pieces) = (Noise(seed), data, Vec::new());
				while !rest.is_empty() {
					let (piece, after) = rest.split_at((noise.next() as usize % (most + 1)).min(rest.len()));
					pieces.push(piece);
					rest = after;
				}
				pieces
			}
		}
	}
}

const CUTS: [Cut; 7] =
	[Cut::Every(1), Cut::Every(7), Cut::Every(63), Cut::Every(usize::MAX), Cut::Random(5, 40), Cut::Random(6, 5_000), Cut::Random(7, 200_000)];

fn samples() -> Vec<(&'static str, Vec<u8>)> {
	let mut noise = Noise(0x0123_4567_89AB_CDEF);
	let text: Vec<u8> = (0..9_000u32).flat_map(|i| format!("line {} of {}: {}\n", i, i % 97, i * i % 1013).into_bytes()).collect();
	let gap = noise.bytes(70_000);
	let mut few = noise.bytes(3_000);
	few.extend((0..40_000).map(|_| if noise.next().is_multiple_of(500) { b'!' } else { b"abc"[noise.next() as usize % 3] }));
	vec![
		("empty", vec![]),
		("one byte", vec![42]),
		("hello", b"hello hello hello hello\n".to_vec()),
		("zeros", vec![0; 100_000]),
		("short noise", noise.bytes(5_000)),
		("noise", noise.bytes(140_000)),
		("text, a gap, the text again", [&text[..], &gap, &text[..5_000]].concat()),
		("text", text),
		("few letters", few),
		("a repeat at the greatest distance", [&gap[..32_768], &gap[..32_768], &gap[..300]].concat()),
	]
}

fn level(n: i64) -> Level {
	Level::new(n).expect("-1 to 9 are levels")
}

fn levels() -> impl Iterator<Item = Level> {
	(-1..=9).map(level)
}

fn compress_cut(data: &[u8], level: Level, cut: Cut) -> Vec<u8> {
	let mut out = Vec::new();
	let mut compressor = Compressor::new(level);
	for piece in cut.pieces(data) {
		compressor.feed(piece, &mut out);
	}
	compressor.finish(&mut out);
	out
}

/// What feeding `input` in pieces gave.
#[derive(Debug, PartialEq)]
struct Fed {
	output: Vec<u8>,
	/// The stream's length, or the error the stream or its end gave.
	end: Result<usize, Error>,
	used: usize,
}

fn decompress_cut(input: &[u8], max_len: usize, cut: Cut) -> Fed {
	let mut decompressor = Decompressor::new(max_len);
	let mut output = Vec::new();
	let mut given = 0;
	let mut feed_all = || -> Result<usize, Error> {
		for piece in cut.pieces(input) {
			let mut rest = piece;
			loop {
				let got = decompressor.feed(rest)?;
				output.extend_from_slice(got.output);
				assert!(output.len() <= max_len, "never past the maximum");
				assert!(got.output.len() <= (1 << 16) + 258, "{} bytes from one call", got.output.len());
				given += got.used;
				rest = &rest[got.used..];
				match got.status {
					Status::HasMore => {}
					Status::NeedsInput => {
						assert!(rest.is_empty(), "all of the piece was used");
						break;
					}
					Status::Ended => return Ok(given),
				}
			}
		}
		decompressor.finish().map(|()| given)
	};
	let end = feed_all();
	if let Err(error) = &end {
		if !matches!(error, Error::CutShort { .. }) {
			assert_eq!(decompressor.feed(b"more").as_ref(), Err(error), "an error stays");
		}
		assert_eq!(decompressor.finish().as_ref(), Err(error));
	}
	Fed { output, end, used: decompressor.used() }
}

#[test]
fn compressing_in_pieces_gives_the_whole_inputs_bytes() {
	for (name, data) in samples() {
		for level in levels() {
			let whole = zlib::compress(&data, level);
			for cut in CUTS {
				// A byte at a time is slow, and adds little at every level.
				if matches!(cut, Cut::Every(1)) && data.len() > 10_000 && level != Level::DEFAULT && Some(level) != Level::new(1) {
					continue;
				}
				assert!(compress_cut(&data, level, cut) == whole, "{name} at {level:?}, cut {cut:?}");
			}
		}
	}
}

#[test]
fn compressing_in_pieces_agrees_around_the_sizes_that_change_the_codec() {
	// A hash table of full size, the window, and one, two and three stored blocks.
	let data = Noise(99).bytes(200_000).iter().map(|b| b % 7).collect::<Vec<u8>>();
	for size in [16_383, 16_384, 16_385, 32_767, 32_768, 32_769, 65_535, 65_536, 131_070, 131_071, 196_605] {
		for level in [0, 1, 4, 6].map(level) {
			let whole = zlib::compress(&data[..size], level);
			for cut in [Cut::Every(63), Cut::Every(65_535), Cut::Random(3, 70_000)] {
				assert!(compress_cut(&data[..size], level, cut) == whole, "{size} bytes at {level:?}, cut {cut:?}");
			}
		}
	}
}

#[test]
fn a_long_run_compresses_the_same_in_pieces() {
	// One block of symbols covers more than 8 MB of this, far more than is kept.
	let data = vec![b' '; 10_000_000];
	for level in [1, 6].map(level) {
		assert!(compress_cut(&data, level, Cut::Every(100_000)) == zlib::compress(&data, level), "{level:?}");
	}
}

#[test]
fn decompressing_in_pieces_gives_the_whole_streams_output_and_count() {
	for (name, data) in samples() {
		for level in levels() {
			let mut stream = zlib::compress(&data, level);
			let len = stream.len();
			stream.extend(zlib::compress(b"the next one", level));
			assert_eq!(zlib::decompress_counted(&stream, data.len()).unwrap().1, len);
			for cut in CUTS {
				let fed = decompress_cut(&stream, data.len(), cut);
				assert_eq!((fed.end, fed.used), (Ok(len), len), "{name} at {level:?}, cut {cut:?}");
				assert!(fed.output == data, "{name} at {level:?}, cut {cut:?}");
			}
		}
	}
}

/// Small streams of every block type, with dynamic codes both short and long.
fn small_streams() -> Vec<(Vec<u8>, usize)> {
	let text: Vec<u8> = (0..400u32).flat_map(|i| format!("{} ", i * i % 300).into_bytes()).collect();
	let stream = |data: &[u8], n| (zlib::compress(data, level(n)), data.len());
	vec![stream(b"", 6), stream(b"hello hello hello", 6), stream(&text, 1), stream(&text, 9), stream(&text[..200], 0)]
}

#[test]
fn pieces_of_every_size_up_to_17_agree() {
	for (stream, len) in small_streams() {
		let whole = zlib::decompress(&stream, len).unwrap();
		for size in 1..=17 {
			let fed = decompress_cut(&stream, len, Cut::Every(size));
			assert_eq!((fed.end, &fed.output), (Ok(stream.len()), &whole), "pieces of {size}");
		}
	}
}

#[test]
fn a_stream_cut_at_any_byte_needs_more_until_the_input_ends() {
	for (stream, len) in small_streams() {
		let whole = zlib::decompress(&stream, len).unwrap();
		for end in 0..stream.len() {
			assert_eq!(zlib::decompress(&stream[..end], len), Err(Error::CutShort { len: end }));
			for cut in [Cut::Every(1), Cut::Every(7), Cut::Every(usize::MAX)] {
				let fed = decompress_cut(&stream[..end], len, cut);
				assert_eq!((fed.end, fed.used), (Err(Error::CutShort { len: end }), end), "cut {cut:?}");
				assert!(whole.starts_with(&fed.output));
			}
		}
	}
}

#[test]
fn damage_anywhere_gives_the_whole_buffers_error_after_the_same_output() {
	let mut noise = Noise(17);
	for (stream, len) in small_streams() {
		for at in 0..stream.len() {
			let mut damaged = stream.clone();
			damaged[at] ^= 1 << (noise.next() % 8);
			damaged.extend(b"what follows");
			let whole = zlib::decompress_counted(&damaged, len);
			let at_once = decompress_cut(&damaged, len, Cut::Every(usize::MAX));
			match &whole {
				Ok((output, used)) => assert_eq!((&at_once.output, &at_once.end), (output, &Ok(*used)), "damage at {at}"),
				Err(error) => assert_eq!(at_once.end.as_ref(), Err(error), "damage at {at}"),
			}
			for cut in [Cut::Every(1), Cut::Every(7), Cut::Every(63), Cut::Random(at as u64 + 1, 20)] {
				assert_eq!(decompress_cut(&damaged, len, cut), at_once, "damage at {at}, cut {cut:?}");
			}
		}
	}
}

#[test]
fn the_input_used_stops_at_the_damage() {
	// A wrong checksum is read whole; a wrong header is two bytes.
	let mut stream = zlib::compress(b"hello", Level::DEFAULT);
	let len = stream.len();
	stream[len - 1] ^= 1;
	stream.extend(b"next");
	assert_eq!(decompress_cut(&stream, 5, Cut::Every(usize::MAX)).used, len);
	assert_eq!(decompress_cut(b"not zlib", 5, Cut::Every(1)).used, 2);
}

#[test]
fn the_maximum_holds_across_pieces() {
	let zeros = vec![0; 5 << 20];
	let noise = Noise(3).bytes(5_000);
	for (data, n) in [(&zeros, 6), (&noise, 6), (&noise, 0)] {
		let stream = zlib::compress(data, level(n));
		// Just past 100,000 the decompressor has let some output go, and has room left over from before.
		for max_len in [0, 1_000, 101_000, 1_001_000, data.len() - 1].into_iter().filter(|&max_len| max_len < data.len()) {
			let whole = zlib::decompress(&stream, max_len);
			assert_eq!(whole, Err(Error::TooLarge { limit: max_len }));
			for cut in [Cut::Every(1), Cut::Every(63), Cut::Every(usize::MAX)] {
				let fed = decompress_cut(&stream, max_len, cut);
				assert_eq!(fed.end, Err(Error::TooLarge { limit: max_len }), "{max_len} bytes at most, cut {cut:?}");
				assert!(data.starts_with(&fed.output));
			}
		}
	}
}

#[test]
fn feeding_past_the_end_uses_nothing() {
	let stream = zlib::compress(b"hello", Level::DEFAULT);
	let mut decompressor = Decompressor::new(5);
	assert_eq!(decompressor.feed(&stream).unwrap().status, Status::Ended);
	let after = decompressor.feed(b"next").unwrap();
	assert_eq!((after.output, after.used, after.status), (&b""[..], 0, Status::Ended));
	assert_eq!(decompressor.finish(), Ok(()));
}

#[test]
fn random_bytes_never_panic() {
	let mut noise = Noise(23);
	for seed in 1..3_000 {
		// A good header, so that the random bytes reach the block decoder.
		let mut input = vec![0x78, 0x9C];
		let len = noise.next() as usize % 200;
		input.extend(noise.bytes(len));
		let at_once = decompress_cut(&input, 1_000, Cut::Every(usize::MAX));
		assert_eq!(decompress_cut(&input, 1_000, Cut::Random(seed, 9)), at_once);
		assert_eq!(zlib::decompress_counted(&input, 1_000).err(), at_once.end.err());
	}
}
