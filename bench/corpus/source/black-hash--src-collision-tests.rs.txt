use super::prefilter::RELATIONS;
use super::vectors::{COUNT, Family, index};
use super::*;
use crate::Sha1;

const SHATTERED: [&[u8]; 2] = [include_bytes!("../../tests/data/shattered-1-prefix.bin"), include_bytes!("../../tests/data/shattered-2-prefix.bin")];
const SHA_MBLES: [&[u8]; 2] = [include_bytes!("../../tests/data/sha-mbles-1.bin"), include_bytes!("../../tests/data/sha-mbles-2.bin")];

/// Each fixture, the plain SHA-1 it is refused with, and the offset of the block that completes the attack.
fn fixtures() -> [(&'static [u8], &'static str, u64); 4] {
	let shattered = "f92d74e3874587aaf443d1db961d4e26dde13e9c";
	let sha_mbles = "8ac60ba76f1999a1ab70223f225aefdc78d4ddc0";
	[(SHATTERED[0], shattered, 256), (SHATTERED[1], shattered, 256), (SHA_MBLES[0], sha_mbles, 576), (SHA_MBLES[1], sha_mbles, 576)]
}

fn hex(d: &[u8]) -> String {
	d.iter().map(|b| format!("{b:02x}")).collect()
}

/// Seeded xorshift bytes: the same every run.
fn noise(seed: u64, len: usize) -> Vec<u8> {
	let mut x = seed | 1;
	(0..len)
		.map(|_| {
			x ^= x << 13;
			x ^= x >> 7;
			x ^= x << 17;
			(x >> 24) as u8
		})
		.collect()
}

fn checked<F: Prefilter>(filter: F, parts: &[&[u8]]) -> Result<[u8; LEN], Collision> {
	let mut h = Sha1Checked::with_prefilter(filter);
	for part in parts {
		h.update(part);
	}
	h.finish()
}

#[test]
fn fixtures_are_real_collisions() {
	for pair in [SHATTERED, SHA_MBLES] {
		assert_ne!(pair[0], pair[1]);
		assert_eq!(pair[0].len(), pair[1].len());
		assert_eq!(Sha1::digest(pair[0]), Sha1::digest(pair[1]));
	}
}

#[test]
fn fixtures_are_refused_with_the_plain_digest_and_the_block() {
	for (data, digest, offset) in fixtures() {
		let e = Sha1Checked::digest(data).expect_err("an attack");
		assert_eq!(hex(&e.digest()), digest);
		assert_eq!(e.digest(), Sha1::digest(data));
		assert_eq!(e.offset(), offset);
		let sevens: Vec<&[u8]> = data.chunks(7).collect();
		assert_eq!(checked(Ubc, &sevens), Err(e));
		assert_eq!(checked(NoPrefilter, &sevens), Err(e));
		assert_eq!(e.to_string(), format!("the data is half of a SHA-1 collision attack (the block at byte {offset} completes one); its SHA-1 is {digest}"));
	}
}

#[test]
fn data_after_the_attack_changes_nothing_but_the_digest() {
	let tail = noise(7, 1000);
	for (data, _, offset) in fixtures() {
		let e = checked(Ubc, &[data, &tail]).expect_err("still an attack");
		assert_eq!(e.offset(), offset);
		assert_eq!(e.digest(), Sha1::digest(&[data, &tail].concat()));
	}
}

#[test]
fn data_before_the_attack_moves_it_off_its_chaining_value() {
	for (data, _, _) in fixtures() {
		let prefix = format!("blob {}\0", data.len());
		let blob = [prefix.as_bytes(), data].concat();
		assert_eq!(Sha1Checked::digest(&blob), Ok(Sha1::digest(&blob)));
	}
}

#[test]
fn one_byte_changed_in_the_block_is_not_an_attack() {
	for (data, _, offset) in fixtures() {
		for at in [0, 1, 31, 63] {
			let mut changed = data.to_vec();
			changed[offset as usize + at] ^= 0x01;
			assert_eq!(Sha1Checked::digest(&changed), Ok(Sha1::digest(&changed)), "byte {at} of the block");
		}
	}
}

#[test]
fn ordinary_data_gets_the_plain_digest() {
	let mut samples: Vec<Vec<u8>> = (0..200).map(|n| noise(n as u64 + 1, n * 37)).collect();
	samples.extend([vec![0; 10_000], vec![0xff; 10_000], b"".to_vec(), b"abc".to_vec()]);
	samples.push(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".to_vec());
	samples.push(vec![b'a'; 1_000_000]);
	for data in &samples {
		assert_eq!(Sha1Checked::digest(data), Ok(Sha1::digest(data)), "{} bytes", data.len());
	}
}

#[test]
fn steps_backwards_undo_steps_forwards() {
	let bytes = noise(99, 64 * 20 + 20 * 20);
	let (blocks, _) = bytes[..64 * 20].as_chunks::<BLOCK>();
	let (states, _) = bytes[64 * 20..].as_chunks::<20>();
	for (block, state) in blocks.iter().zip(states) {
		let w = sha1::expand(block);
		let mut s: State = [0; 5];
		for (word, b) in s.iter_mut().zip(state.as_chunks::<4>().0) {
			*word = u32::from_be_bytes(*b);
		}
		for t in 0..80 {
			let mut moved = s;
			sha1::steps(&mut moved, &w, t..t + 1);
			assert_ne!(moved, s);
			sha1::step_back(&mut moved, &w, t);
			assert_eq!(moved, s, "step {t}");
		}
	}
}

/// The result with and without the pre-filter.
fn both(data: &[u8]) -> (Result<[u8; LEN], Collision>, Result<[u8; LEN], Collision>) {
	(checked(Ubc, &[data]), checked(NoPrefilter, &[data]))
}

#[test]
fn the_prefilter_changes_no_result() {
	for (data, _, _) in fixtures() {
		let (ubc, all) = both(data);
		assert!(ubc.is_err());
		assert_eq!(ubc, all);
		// Single bits flipped, a spread of them across the file.
		for bit in (0..data.len() * 8).step_by(29) {
			let mut flipped = data.to_vec();
			flipped[bit / 8] ^= 1 << (bit % 8);
			let (ubc, all) = both(&flipped);
			assert_eq!(ubc, all, "bit {bit} flipped");
		}
	}
	let random = noise(2017, 2 << 20);
	let (ubc, all) = both(&random);
	assert_eq!(ubc, Ok(Sha1::digest(&random)));
	assert_eq!(ubc, all);
}

#[test]
fn the_prefilter_keeps_the_vector_that_finds_the_fixtures() {
	let found = 1 << index(Family::Two, 52, 0);
	for (data, offsets) in [(SHATTERED, [192, 256]), (SHA_MBLES, [512, 576])].iter().flat_map(|(pair, offsets)| pair.iter().map(move |d| (*d, *offsets))) {
		for offset in offsets {
			let block: &[u8; BLOCK] = data[offset..offset + BLOCK].try_into().expect("a whole block");
			assert_ne!(Ubc.candidates(&sha1::expand(block)) & found, 0, "the block at {offset}");
		}
	}
}

#[test]
fn the_table_is_the_specs() {
	assert_eq!(RELATIONS.len(), 372);
	let mut seen = 0u32;
	for r in &RELATIONS {
		seen |= 1 << r.dv;
		assert!((35..=64).contains(&r.j) && (35..=64).contains(&r.k));
		assert!(r.p < 31 && r.q < 31 && r.c <= 1);
	}
	assert_eq!(seen.count_ones() as usize, COUNT);
}

#[test]
fn the_prefilter_passes_about_one_vector_in_twenty_blocks() {
	let blocks = 20_000;
	let bytes = noise(58, blocks * BLOCK);
	let (blocks, _) = bytes.as_chunks::<BLOCK>();
	let passed: u32 = blocks.iter().map(|b| Ubc.candidates(&sha1::expand(b)).count_ones()).sum();
	let rate = f64::from(passed) / blocks.len() as f64;
	println!("{rate} vectors per block pass the pre-filter");
	assert!((0.03..=0.08).contains(&rate), "{rate} vectors per block");
}

/// Not in the merge gate: `cargo test --release -- --ignored --nocapture speed_report`.
#[test]
#[ignore = "a speed report, not a test"]
fn speed_report() {
	let data = noise(1, 256 << 20);
	let mb = data.len() as f64 / 1e6;
	let time = |name: &str, f: &dyn Fn() -> [u8; LEN]| {
		let start = std::time::Instant::now();
		let d = f();
		let secs = start.elapsed().as_secs_f64();
		println!("{name:<32} {:>8.0} MB/s  {}", mb / secs, hex(&d));
	};
	time("Sha1", &|| Sha1::digest(&data));
	time("Sha1Checked (Ubc)", &|| checked(Ubc, &[&data]).expect("not an attack"));
	time("Sha1Checked (NoPrefilter)", &|| checked(NoPrefilter, &[&data]).expect("not an attack"));
}

#[test]
fn the_bit_sliced_prefilter_reads_the_table_plainly() {
	let bytes = noise(65, 5000 * BLOCK);
	let (blocks, _) = bytes.as_chunks::<BLOCK>();
	for (n, block) in blocks.iter().enumerate() {
		let w = sha1::expand(block);
		let plain = RELATIONS.iter().filter(|r| !r.holds(&w)).fold(u32::MAX, |keep, r| keep & !(1 << r.dv));
		assert_eq!(Ubc.candidates(&w), plain, "block {n}");
	}
}
