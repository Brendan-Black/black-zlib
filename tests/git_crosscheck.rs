//! Checks the zlib module against another implementation by way of the reference git, which
//! stores each loose object as one zlib stream at the level `core.looseCompression` sets.
//! Streams git wrote at every level must decompress here, and git must read and check the
//! streams written here. Skipped (passing) where git isn't installed.
//!
//! `cargo test --test git_crosscheck -- --nocapture` also prints how our sizes compare with
//! git's at each level.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use black_zlib::{Level, zlib};

/// Run git in `repo`, feeding it `input`, and return its output. git sees no configuration
/// but the repository's own: its home is the repository, and the system's is ignored.
fn git(repo: &Path, args: &[&str], input: &[u8]) -> Option<Vec<u8>> {
	let mut child = Command::new("git")
		.arg("-C")
		.arg(repo)
		.args(args)
		.env("HOME", repo)
		.env("XDG_CONFIG_HOME", repo)
		.env("GIT_CONFIG_NOSYSTEM", "1")
		.env_remove("GIT_CONFIG_GLOBAL")
		.env_remove("GIT_DIR")
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::null())
		.spawn()
		.ok()?;
	let mut stdin = child.stdin.take().expect("stdin was piped");
	let input = input.to_vec();
	// Write on another thread so a full output pipe can't deadlock us.
	let writer = std::thread::spawn(move || stdin.write_all(&input));
	let out = child.wait_with_output().expect("waiting for the tool");
	writer.join().expect("the writer thread").expect("writing the tool's input");
	assert!(out.status.success(), "git {args:?} failed");
	Some(out.stdout)
}

/// A fresh bare repository, removed when dropped.
struct Repo(PathBuf);

impl Repo {
	/// `None` where git isn't installed.
	fn new() -> Option<Repo> {
		static N: AtomicUsize = AtomicUsize::new(0);
		let n = N.fetch_add(1, Ordering::Relaxed);
		let dir = std::env::temp_dir().join(format!("black-zlib-git-{}-{n}", std::process::id()));
		// Left over from an earlier run that failed, at most.
		match std::fs::remove_dir_all(&dir) {
			Err(e) if e.kind() != std::io::ErrorKind::NotFound => panic!("removing {}: {e}", dir.display()),
			_ => {}
		}
		std::fs::create_dir_all(&dir).expect("creating a temporary directory");
		let repo = Repo(dir);
		if git(&repo.0, &["init", "--quiet", "--bare"], b"").is_none() {
			eprintln!("git isn't installed; skipping");
			return None;
		}
		Some(repo)
	}

	/// Where git keeps the loose object `id` (in hex).
	fn object_path(&self, id: &str) -> PathBuf {
		self.0.join("objects").join(&id[..2]).join(&id[2..])
	}

	/// Store `data` as a blob the way git does at `level` (-1 to 9); return its id.
	fn git_write(&self, data: &[u8], level: i64) -> String {
		let setting = format!("core.looseCompression={level}");
		let out = git(&self.0, &["-c", &setting, "hash-object", "-w", "--stdin"], data).expect("git is installed: Repo::new checked");
		String::from_utf8(out).expect("git prints object IDs as text").trim().to_string()
	}

	/// The id git gives `data` as a blob, without storing it.
	fn blob_id(&self, data: &[u8]) -> String {
		let out = git(&self.0, &["hash-object", "--stdin"], data).expect("git is installed: Repo::new checked");
		String::from_utf8(out).expect("git prints object IDs as text").trim().to_string()
	}
}

impl Drop for Repo {
	fn drop(&mut self) {
		if let Err(e) = std::fs::remove_dir_all(&self.0) {
			eprintln!("couldn't remove the test repository {}: {e}", self.0.display());
		}
	}
}

/// A loose object's uncompressed bytes: `blob <size>\0` and the data.
fn loose_blob(data: &[u8]) -> Vec<u8> {
	let mut v = format!("blob {}\0", data.len()).into_bytes();
	v.extend_from_slice(data);
	v
}

/// Deterministic noise, which doesn't compress.
fn noise(len: usize, mut seed: u64) -> Vec<u8> {
	(0..len)
		.map(|_| {
			seed ^= seed << 13;
			seed ^= seed >> 7;
			seed ^= seed << 17;
			seed as u8
		})
		.collect()
}

/// Samples that reach every path of a deflate encoder.
fn samples() -> Vec<(&'static str, Vec<u8>)> {
	let lines: Vec<u8> = (0..9000u32).flat_map(|i| format!("line {} says {}\n", i % 113, i * 37 % 1009).into_bytes()).collect();
	let mut gap = lines.clone();
	gap.extend(noise(70_000, 5));
	gap.extend_from_slice(&lines[..5000]);
	let mut alphabet = noise(3000, 6);
	let picks = noise(40_000, 7);
	alphabet.extend(picks.iter().map(|&p| if p == 0 { b'z' } else { b"abc"[usize::from(p % 3)] }));
	// Something shaped like source code: repeated structure with varying names and numbers.
	let mut source = String::new();
	for i in 0..4000u32 {
		source += &format!("    let value_{} = compute(&table[{}], {}) + offset_{};\n", i % 37, i % 211, i * 7 % 1000, i % 5);
		if i % 9 == 0 {
			source += "    // keep going until every entry has been handled\n";
		}
	}
	let mut pixels = Vec::new();
	for i in 0..60_000u32 {
		pixels.extend(if i % 700 < 500 { [200, 200, 200, 255] } else { [(i % 251) as u8, (i / 300) as u8, 7, 255] });
	}
	vec![
		("empty", vec![]),
		("one byte", b"a".to_vec()),
		("hello", b"hello hello hello hello\n".to_vec()),
		("zeros", vec![0; 100_000]),
		("short noise", noise(5000, 1)),
		("long noise", noise(140_000, 2)),
		("lines", lines),
		("lines, noise, lines", gap),
		("three letters", alphabet),
		("source", source.into_bytes()),
		("pixels", pixels),
		("a megabyte of zeros", vec![0; 1 << 20]),
	]
}

#[test]
fn reads_what_git_wrote_at_every_level() {
	let Some(repo) = Repo::new() else { return };
	for (name, data) in samples() {
		let want = loose_blob(&data);
		for level in -1..=9 {
			let id = repo.git_write(&data, level);
			let file = std::fs::read(repo.object_path(&id)).unwrap();
			let (got, used) = zlib::decompress_counted(&file, want.len()).unwrap();
			assert!(got == want, "{name} at level {level}: wrong bytes");
			assert_eq!(used, file.len(), "{name} at level {level}: stream length");
			std::fs::remove_file(repo.object_path(&id)).unwrap();
		}
	}
}

#[test]
fn git_reads_what_we_wrote_at_every_level() {
	let Some(repo) = Repo::new() else { return };
	for (name, data) in samples() {
		let id = repo.blob_id(&data);
		let path = repo.object_path(&id);
		std::fs::create_dir_all(path.parent().unwrap()).unwrap();
		for n in -1..=9 {
			std::fs::write(&path, zlib::compress(&loose_blob(&data), Level::new(n).unwrap())).unwrap();
			let got = git(&repo.0, &["cat-file", "-p", &id], b"").unwrap();
			assert!(got == data, "{name} at level {n}: git read back different bytes");
			// fsck inflates the object and checks that it hashes to its name.
			git(&repo.0, &["fsck", "--strict", "--no-dangling"], b"").unwrap();
		}
		std::fs::remove_file(&path).unwrap();
	}
}

/// Our size at each level against git's, on all the samples together. Run with
/// `--nocapture` to see the table. Fails only if we come out more than 10 % bigger.
#[test]
fn sizes_against_git() {
	let Some(repo) = Repo::new() else { return };
	let samples = samples();
	eprintln!("level    git bytes   ours bytes    ours/git");
	for n in 0..=9 {
		let (mut theirs, mut ours) = (0usize, 0usize);
		for (_, data) in &samples {
			let id = repo.git_write(data, n);
			theirs += std::fs::metadata(repo.object_path(&id)).unwrap().len() as usize;
			std::fs::remove_file(repo.object_path(&id)).unwrap();
			ours += zlib::compress(&loose_blob(data), Level::new(n).unwrap()).len();
		}
		let ratio = ours as f64 / theirs as f64;
		eprintln!("{n:>5} {theirs:>12} {ours:>12} {ratio:>11.3}");
		assert!(ratio < 1.10, "level {n}: {ours} bytes against git's {theirs}");
	}
}
