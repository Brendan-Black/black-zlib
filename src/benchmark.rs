//! The benchmark that chose each level's search settings (`LEVELS` in `deflate.rs`), against
//! the reference git. Outside the merge gate; run it on a quiet machine with
//!
//! ```text
//! cargo test --release --lib benchmark -- --ignored --nocapture --test-threads 1
//! ```
//!
//! `benchmark::choose` searches the settings and prints a new `LEVELS`; `benchmark::compare`
//! measures the levels as they are and prints the table the README records.
//! `benchmark::decompress` needs no git, and prints how fast streams of each size decompress.
//! `benchmark::compress` and `benchmark::index_limits` need none either: how fast each level compresses in
//! memory, and what the quickest levels gain and lose with each index limit.
//!
//! The corpus is fixed: the files committed under `bench/corpus` (source code and prose from
//! the black crates and gowonow, and a small executable built from Rust), and files generated
//! here from fixed seeds (JSON, CSV, a PNG, zeros, random bytes and a large log). Each file is
//! compressed as git compresses a loose object: `blob <size>\0` and the file, as one zlib
//! stream.
//!
//! Like for like, both sides are timed writing loose objects. git's time at a level is that
//! of `hash-object -w --stdin-paths` over the corpus, less that of the same command without
//! `-w`, which reads and hashes but neither compresses nor writes. Ours is the time to
//! compress each object and write it to a file. Each time is the least of several runs.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::deflate::{LEVELS, LONGEST_MATCH, Search, deflate_with};
use crate::{Level, checksum, zlib};

/// Runs of each timing; the least is kept.
const RUNS: usize = 5;
/// The share of the reference's time a trial may take, compressing in memory.
const TIME_MARGIN: f64 = 0.85;

/// A file of the corpus.
struct Sample {
	name: String,
	data: Vec<u8>,
}

impl Sample {
	/// The bytes git compresses for the file as a loose object.
	fn loose(&self) -> Vec<u8> {
		let mut v = format!("blob {}\0", self.data.len()).into_bytes();
		v.extend_from_slice(&self.data);
		v
	}
}

/// xorshift64: deterministic bytes from a seed.
struct Noise(u64);

impl Noise {
	fn next(&mut self) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0
	}

	fn below(&mut self, n: u64) -> u64 {
		self.next() % n
	}

	fn bytes(&mut self, len: usize) -> Vec<u8> {
		(0..len).map(|_| self.next() as u8).collect()
	}
}

const WORDS: [&str; 48] = [
	"alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet", "kilo", "lima", "mike", "november", "oscar", "papa", "quebec",
	"romeo", "sierra", "tango", "uniform", "victor", "whiskey", "xray", "yankee", "zulu", "red", "green", "blue", "amber", "violet", "north", "south", "east",
	"west", "river", "stone", "cloud", "harbor", "meadow", "lantern", "copper", "silver", "maple", "cedar", "orchard", "signal", "ledger",
];

fn json(len: usize) -> Vec<u8> {
	let mut r = Noise(11);
	let mut out = String::from("[\n");
	let mut id = 0;
	while out.len() < len {
		id += 1;
		let w = |r: &mut Noise| WORDS[r.below(WORDS.len() as u64) as usize];
		out += &format!(
			"  {{\"id\": {id}, \"name\": \"{} {}\", \"active\": {}, \"score\": {}.{:02}, \"tags\": [\"{}\", \"{}\"], \"owner\": {{\"login\": \"{}{}\", \"since\": \"20{:02}-{:02}-{:02}\"}}}},\n",
			w(&mut r),
			w(&mut r),
			r.below(2) == 0,
			r.below(1000),
			r.below(100),
			w(&mut r),
			w(&mut r),
			w(&mut r),
			r.below(10_000),
			r.below(30),
			1 + r.below(12),
			1 + r.below(28),
		);
	}
	out += "  {}\n]\n";
	out.into_bytes()
}

fn csv(len: usize) -> Vec<u8> {
	let mut r = Noise(12);
	let mut out = String::from("date,region,product,units,unit_price,total,rep\n");
	while out.len() < len {
		let units = 1 + r.below(500);
		let cents = 100 + r.below(50_000);
		out += &format!(
			"2026-{:02}-{:02},{},{}-{},{units},{}.{:02},{}.{:02},{}\n",
			1 + r.below(12),
			1 + r.below(28),
			WORDS[31 + r.below(4) as usize],
			WORDS[r.below(26) as usize],
			r.below(100),
			cents / 100,
			cents % 100,
			units * cents / 100,
			units * cents % 100,
			WORDS[r.below(WORDS.len() as u64) as usize],
		);
	}
	out.into_bytes()
}

/// A server log of `len` bytes: the large blob.
fn log(len: usize) -> Vec<u8> {
	let mut r = Noise(13);
	let mut out = String::new();
	let mut ms = 0u64;
	let paths = ["/api/v1/users", "/api/v1/orders", "/static/app.js", "/static/style.css", "/health", "/api/v1/search", "/login"];
	let levels = ["INFO", "INFO", "INFO", "DEBUG", "WARN", "ERROR"];
	while out.len() < len {
		ms += r.below(250);
		let path = paths[r.below(paths.len() as u64) as usize];
		let level = levels[r.below(levels.len() as u64) as usize];
		out += &format!(
			"2026-03-{:02}T{:02}:{:02}:{:02}.{:03}Z {level} req={:016x} {} {path}/{} status={} bytes={} ms={}\n",
			1 + ms / 86_400_000 % 28,
			ms / 3_600_000 % 24,
			ms / 60_000 % 60,
			ms / 1000 % 60,
			ms % 1000,
			r.next(),
			if r.below(4) == 0 { "POST" } else { "GET" },
			r.below(5000),
			[200, 200, 200, 304, 404, 500][r.below(6) as usize],
			r.below(100_000),
			r.below(900),
		);
	}
	out.into_bytes()
}

/// A PNG of a synthetic picture, its pixels compressed once with fixed settings, so the
/// corpus doesn't change as the levels do.
fn png() -> Vec<u8> {
	let (width, height) = (640u32, 480u32);
	let mut r = Noise(14);
	let mut raw = Vec::new();
	for y in 0..height {
		raw.push(1); // Sub filter
		let mut prev = [0u8; 3];
		for x in 0..width {
			let (dx, dy) = (x as i64 - 320, y as i64 - 240);
			let px = if dx * dx + dy * dy < 150 * 150 {
				[200, (x / 3) as u8, (y / 2) as u8]
			} else if (x / 40 + y / 40) % 2 == 0 {
				[30, 60, 90]
			} else {
				[(x ^ y) as u8, (x * y / 256) as u8, r.below(8) as u8 + 100]
			};
			raw.extend([px[0].wrapping_sub(prev[0]), px[1].wrapping_sub(prev[1]), px[2].wrapping_sub(prev[2])]);
			prev = px;
		}
	}
	let packed = deflate_with(&raw, Search { depth: 128, defer_limit: Some(32), stop_length: 258, index_limit: 258 });
	let mut idat = vec![0x78, 0xDA];
	idat.extend(packed);
	idat.extend(checksum::adler32(&raw).to_be_bytes());
	let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
	let mut chunk = |kind: &[u8; 4], body: &[u8]| {
		out.extend((body.len() as u32).to_be_bytes());
		let start = out.len();
		out.extend(kind);
		out.extend(body);
		let crc = checksum::crc32(&out[start..]);
		out.extend(crc.to_be_bytes());
	};
	let mut ihdr = Vec::new();
	ihdr.extend(width.to_be_bytes());
	ihdr.extend(height.to_be_bytes());
	ihdr.extend([8, 2, 0, 0, 0]);
	chunk(b"IHDR", &ihdr);
	chunk(b"IDAT", &idat);
	chunk(b"IEND", &[]);
	out
}

fn corpus() -> Vec<Sample> {
	let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench").join("corpus");
	let mut files = Vec::new();
	let mut pending = vec![dir.clone()];
	while let Some(d) = pending.pop() {
		for entry in std::fs::read_dir(&d).expect("reading the corpus directory") {
			let path = entry.expect("reading the corpus directory").path();
			if path.is_dir() {
				pending.push(path);
			} else {
				files.push(path);
			}
		}
	}
	files.sort();
	let mut samples: Vec<Sample> = files
		.into_iter()
		.map(|path| Sample {
			name: path.strip_prefix(&dir).expect("under the corpus directory").display().to_string(),
			data: std::fs::read(&path).expect("reading a corpus file"),
		})
		.collect();
	let generated = [
		("generated/records.json", json(1 << 20)),
		("generated/sales.csv", csv(1 << 20)),
		("generated/picture.png", png()),
		("generated/zeros", vec![0; 1 << 20]),
		("generated/random", Noise(15).bytes(1 << 20)),
		("generated/server.log", log(6 << 20)),
	];
	samples.extend(generated.into_iter().map(|(name, data)| Sample { name: name.to_string(), data }));
	samples
}

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
	fn new(name: &str) -> Scratch {
		let dir = std::env::temp_dir().join(format!("black-zlib-bench-{}-{name}", std::process::id()));
		if dir.exists() {
			std::fs::remove_dir_all(&dir).expect("removing an old scratch directory");
		}
		std::fs::create_dir_all(&dir).expect("making a scratch directory");
		Scratch(dir)
	}
}

impl Drop for Scratch {
	fn drop(&mut self) {
		if let Err(e) = std::fs::remove_dir_all(&self.0) {
			eprintln!("couldn't remove {}: {e}", self.0.display());
		}
	}
}

/// Run the reference git in `dir`, away from the user's configuration, and time it.
fn git(dir: &Path, args: &[&str], input: &[u8]) -> (Vec<u8>, Duration) {
	let start = Instant::now();
	let mut child = Command::new("git")
		.arg("-C")
		.arg(dir)
		.args(args)
		.env("HOME", dir)
		.env("XDG_CONFIG_HOME", dir)
		.env("GIT_CONFIG_NOSYSTEM", "1")
		.env_remove("GIT_CONFIG_GLOBAL")
		.env_remove("GIT_DIR")
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.spawn()
		.expect("running git");
	let mut stdin = child.stdin.take().expect("stdin was piped");
	stdin.write_all(input).expect("writing to git");
	drop(stdin);
	let out = child.wait_with_output().expect("waiting for git");
	let took = start.elapsed();
	assert!(out.status.success(), "git {args:?} failed");
	(out.stdout, took)
}

/// The reference's total loose-object size and time to compress and write at each level 0
/// to 9.
fn reference(samples: &[Sample]) -> Vec<(usize, Duration)> {
	let files = Scratch::new("files");
	let mut paths = String::new();
	for (k, s) in samples.iter().enumerate() {
		let path = files.0.join(k.to_string());
		std::fs::write(&path, &s.data).expect("writing a corpus file");
		paths += &format!("{}\n", path.display());
	}
	let fresh = |name: &str| {
		let repo = Scratch::new(name);
		git(&repo.0, &["init", "--quiet", "--bare"], b"");
		repo
	};
	let hash_only = (0..RUNS)
		.map(|_| {
			let repo = fresh("hash");
			git(&repo.0, &["hash-object", "--stdin-paths"], paths.as_bytes()).1
		})
		.min()
		.expect("RUNS > 0");
	(0..=9)
		.map(|n| {
			let setting = format!("core.looseCompression={n}");
			let mut best = Duration::MAX;
			let mut size = 0;
			for _ in 0..RUNS {
				let repo = fresh("write");
				let (ids, took) = git(&repo.0, &["-c", &setting, "hash-object", "-w", "--stdin-paths"], paths.as_bytes());
				best = best.min(took.saturating_sub(hash_only));
				let ids = String::from_utf8(ids).expect("git prints ids as text");
				size = ids.lines().map(|id| std::fs::metadata(repo.0.join("objects").join(&id[..2]).join(&id[2..])).expect("a loose object").len() as usize).sum();
			}
			(size, best)
		})
		.collect()
}

/// Our total size and time to compress and write every loose object, compressing with
/// `compress`.
fn ours(samples: &[Sample], compress: impl Fn(&[u8]) -> Vec<u8>) -> (usize, Duration) {
	let loose: Vec<Vec<u8>> = samples.iter().map(Sample::loose).collect();
	let mut best = Duration::MAX;
	let mut size = 0;
	for _ in 0..RUNS {
		let out = Scratch::new("ours");
		let start = Instant::now();
		size = 0;
		for (k, l) in loose.iter().enumerate() {
			let z = compress(l);
			size += z.len();
			let temp = out.0.join(format!("tmp-{k}"));
			std::fs::write(&temp, &z).expect("writing an object");
			std::fs::rename(&temp, out.0.join(k.to_string())).expect("renaming an object");
		}
		best = best.min(start.elapsed());
	}
	(size, best)
}

/// Total size and the least time of two to compress the corpus with `search`, in memory.
fn trial(loose: &[Vec<u8>], search: Search) -> (usize, Duration) {
	let mut best = Duration::MAX;
	let mut size = 0;
	for _ in 0..2 {
		let start = Instant::now();
		size = loose.iter().map(|l| deflate_with(l, search).len() + 6).sum();
		best = best.min(start.elapsed());
	}
	(size, best)
}

fn mb_per_s(bytes: usize, t: Duration) -> f64 {
	bytes as f64 / t.as_secs_f64() / 1e6
}

/// The size target at level `n` (1 to 9): within 5 % of the reference's at 1 to 3, 3 % above.
fn size_target(n: usize, reference: usize) -> usize {
	let percent = if n <= 3 { 105 } else { 103 };
	reference * percent / 100
}

#[test]
#[ignore = "a benchmark: minutes long, and needs the reference git"]
fn choose() {
	if cfg!(debug_assertions) {
		panic!("run the benchmark with --release");
	}
	let samples = corpus();
	let loose: Vec<Vec<u8>> = samples.iter().map(Sample::loose).collect();
	let total: usize = loose.iter().map(Vec::len).sum();
	let reference = reference(&samples);
	eprintln!("corpus: {} files, {total} bytes", samples.len());
	let depths = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 512, 1024, 2048];
	let defers = [None, Some(8), Some(16), Some(32), Some(64), Some(258)];
	let stops = [16, 32, 64, 128, 258];
	let indexes = [8, 16, 258];
	let mut trials: Vec<(Search, usize, Duration)> = Vec::new();
	for &depth in &depths {
		for &defer_limit in &defers {
			for &stop_length in &stops {
				for &index_limit in &indexes {
					// Deferring past the stop length changes nothing; limiting the index is for
					// the quickest settings, which don't defer.
					if defer_limit.is_some_and(|d| d > stop_length) || defer_limit.is_some() && index_limit != 258 {
						continue;
					}
					let search = Search { depth, defer_limit, stop_length, index_limit };
					let (size, t) = trial(&loose, search);
					trials.push((search, size, t));
				}
			}
		}
		eprintln!("depth {depth} done: {} trials", trials.len());
	}
	// Level by level, among settings no bigger than the level below's: the smallest within the
	// size target that beats the reference's time by a margin (left for writing the objects,
	// which trials don't time); failing that, the quickest within the size target; failing
	// that, the smallest. The smallest within a time budget was open to the level below, whose
	// budget is smaller, so times can't fall.
	let mut chosen: Vec<(Search, usize, Duration)> = Vec::new();
	for (n, &(ref_size, ref_time)) in reference.iter().enumerate().skip(1) {
		let target = size_target(n, ref_size);
		let budget = ref_time.mul_f64(TIME_MARGIN);
		let below = chosen.last().map_or(usize::MAX, |c| c.1);
		let open: Vec<_> = trials.iter().filter(|t| t.1 <= below).collect();
		let in_target: Vec<_> = open.iter().filter(|t| t.1 <= target).collect();
		let pick = in_target
			.iter()
			.filter(|t| t.2 <= budget)
			.min_by_key(|t| (t.1, t.2))
			.or_else(|| in_target.iter().min_by_key(|t| t.2))
			.map(|t| ***t)
			.or_else(|| open.iter().min_by_key(|t| (t.1, t.2)).map(|t| **t))
			.expect("some trial");
		chosen.push(pick);
	}
	eprintln!("level  ref bytes  our bytes  ratio  ref MB/s  our MB/s (in memory)  settings");
	for (n, c) in chosen.iter().enumerate() {
		let (rs, rt) = reference[n + 1];
		eprintln!("{:>5} {rs:>10} {:>10} {:>6.3} {:>9.1} {:>9.1}  {:?}", n + 1, c.1, c.1 as f64 / rs as f64, mb_per_s(total, rt), mb_per_s(total, c.2), c.0);
	}
	eprintln!("const LEVELS: [Search; 9] = [");
	for c in &chosen {
		let Search { depth, defer_limit, stop_length, index_limit } = c.0;
		eprintln!("\tSearch {{ depth: {depth}, defer_limit: {defer_limit:?}, stop_length: {stop_length}, index_limit: {index_limit} }},");
	}
	eprintln!("];");
}

#[test]
#[ignore = "a benchmark: minutes long, and needs the reference git"]
fn compare() {
	if cfg!(debug_assertions) {
		panic!("run the benchmark with --release");
	}
	let samples = corpus();
	let total: usize = samples.iter().map(|s| s.loose().len()).sum();
	let reference = reference(&samples);
	let mut rows = Vec::new();
	for n in 0..=9 {
		let level = Level::new(n).expect("0 to 9 are levels");
		rows.push(ours(&samples, |l| zlib::compress(l, level)));
	}
	// The default: the knee of size against time over levels 1 to 9, the level furthest below
	// the straight line from level 1 to level 9 once both are scaled to 0 to 1.
	let (t1, t9) = (rows[1].1.as_secs_f64(), rows[9].1.as_secs_f64());
	let (s1, s9) = (rows[1].0 as f64, rows[9].0 as f64);
	let knee = (1..=9)
		.max_by(|&a, &b| {
			let below = |n: usize| {
				let x = (rows[n].1.as_secs_f64() - t1) / (t9 - t1);
				let y = (rows[n].0 as f64 - s9) / (s1 - s9);
				1.0 - x - y
			};
			below(a).total_cmp(&below(b))
		})
		.expect("nine levels");
	println!("Corpus: {} files, {total} bytes as loose objects.", samples.len());
	let mut groups: Vec<(String, usize, usize)> = Vec::new();
	for s in &samples {
		let group = s.name.split('/').next().expect("split gives one piece at least").to_string();
		match groups.iter_mut().find(|g| g.0 == group) {
			Some(g) => (g.1, g.2) = (g.1 + 1, g.2 + s.data.len()),
			None => groups.push((group, 1, s.data.len())),
		}
	}
	for (group, files, bytes) in groups {
		println!("- {group}: {files} files, {bytes} bytes");
	}
	println!();
	println!("| Level | git bytes | our bytes | ours / git | git MB/s | our MB/s | ours / git |");
	println!("|---|---|---|---|---|---|---|");
	for n in 0..=9 {
		let ((rs, rt), (os, ot)) = (reference[n], rows[n]);
		let (rm, om) = (mb_per_s(total, rt), mb_per_s(total, ot));
		println!("| {n} | {rs} | {os} | {:.3} | {rm:.1} | {om:.1} | {:.2} |", os as f64 / rs as f64, om / rm);
	}
	println!();
	println!("Knee of size against time (the default level): {knee}");
}

/// How fast streams of each size decompress: a second or so, and needs nothing but the corpus.
#[test]
#[ignore = "a benchmark: only for reading its figures"]
fn decompress() {
	/// Rounds over every kind, taken in turn so that other work on the machine hits them alike.
	const ROUNDS: usize = 40;
	if cfg!(debug_assertions) {
		panic!("run the benchmark with --release");
	}
	let samples = corpus();
	let sized = |least: usize, most: usize| samples.iter().map(|s| &s.data[..]).filter(|d| (least..=most).contains(&d.len())).collect::<Vec<_>>();
	let texts = sized(1, 1 << 16);
	let kinds = [
		("pieces of 40 bytes", texts.iter().flat_map(|d| d.chunks(40)).step_by(20).collect()),
		("pieces of 250 bytes", texts.iter().flat_map(|d| d.chunks(250)).step_by(5).collect()),
		("files under 4 KiB", sized(1, (4 << 10) - 1)),
		("files of 4 to 64 KiB", sized(4 << 10, 1 << 16)),
		("larger files", sized((1 << 16) + 1, usize::MAX)),
	];
	let mut rows = kinds.map(|(name, kind)| {
		let streams: Vec<(Vec<u8>, usize)> = kind.iter().map(|d| (zlib::compress(d, Level::DEFAULT), d.len())).collect();
		(name, streams, Duration::MAX)
	});
	for _ in 0..ROUNDS {
		for (_, streams, least) in &mut rows {
			let start = Instant::now();
			for (stream, len) in &*streams {
				std::hint::black_box(zlib::decompress(stream, *len).expect("a stream just made is good"));
			}
			*least = start.elapsed().min(*least);
		}
	}
	println!("| Streams | count | ns a stream | MB/s |");
	println!("|---|---|---|---|");
	for (name, streams, least) in rows {
		let bytes = streams.iter().map(|(_, len)| len).sum();
		println!("| {name} | {} | {:.0} | {:.0} |", streams.len(), least.as_secs_f64() * 1e9 / streams.len() as f64, mb_per_s(bytes, least));
	}
}

/// The least time of many rounds to compress the corpus with each of `searches`, taken in turn, and the bytes it makes.
fn in_turn(loose: &[Vec<u8>], searches: &[Search]) -> Vec<(usize, Duration)> {
	const ROUNDS: usize = 15;
	let mut rows = vec![(0, Duration::MAX); searches.len()];
	for _ in 0..ROUNDS {
		for (&search, (size, least)) in searches.iter().zip(&mut rows) {
			let start = Instant::now();
			*size = loose.iter().map(|l| deflate_with(l, search).len()).sum();
			*least = start.elapsed().min(*least);
		}
	}
	rows
}

/// How fast each level compresses in memory: a minute or so, and needs nothing but the corpus.
#[test]
#[ignore = "a benchmark: only for reading its figures"]
fn compress() {
	if cfg!(debug_assertions) {
		panic!("run the benchmark with --release");
	}
	let loose: Vec<Vec<u8>> = corpus().iter().map(Sample::loose).collect();
	let total = loose.iter().map(Vec::len).sum();
	println!("| Level | bytes | MB/s |");
	println!("|---|---|---|");
	for (n, (size, least)) in in_turn(&loose, &LEVELS).into_iter().enumerate() {
		println!("| {} | {size} | {:.1} |", n + 1, mb_per_s(total, least));
	}
}

/// What each index limit does to the size and the speed of the greedy levels.
#[test]
#[ignore = "a benchmark: only for reading its figures"]
fn index_limits() {
	const LIMITS: [usize; 11] = [0, 3, 4, 6, 8, 10, 12, 16, 32, 64, LONGEST_MATCH];
	if cfg!(debug_assertions) {
		panic!("run the benchmark with --release");
	}
	let loose: Vec<Vec<u8>> = corpus().iter().map(Sample::loose).collect();
	let total = loose.iter().map(Vec::len).sum();
	println!("| Level | index limit | bytes | MB/s |");
	println!("|---|---|---|---|");
	for (n, level) in LEVELS.iter().enumerate().take(4) {
		let searches = LIMITS.map(|index_limit| Search { index_limit, ..*level });
		for (limit, (size, least)) in LIMITS.iter().zip(in_turn(&loose, &searches)) {
			println!("| {} | {limit} | {size} | {:.1} |", n + 1, mb_per_s(total, least));
		}
	}
}
