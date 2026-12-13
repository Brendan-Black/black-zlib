//! The 32 disturbance vectors the 2017 paper checks, and the message difference each one implies.
//!
//! A disturbance vector (DV) is a sequence of words that obeys SHA-1's message expansion, so any 16 consecutive words
//! fix it. The papers name each one by a family (I or II), a step K and a bit b, which fix the 16 words from K to K+15.
//! Everything else here is derived from those names when the crate is compiled.

use crate::sha1::Expanded;

/// How many vectors there are. A set of them fits the bits of a `u32`.
pub(crate) const COUNT: usize = 32;

/// The first step a DV's words are needed for: the message difference at step t reaches back to DV_{t-5}.
const FIRST: i32 = -5;

/// DV_t for t from −5 to 79, at index t + 5.
pub(crate) type Words = [u32; 85];

/// The two ways the papers build a DV's defining window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Family {
	/// Only the window's last word is set: 2^b.
	One,
	/// The window's last word is 2^b, and its second and fourth are 2^(b−1), rotated.
	Two,
}

/// The two steps a DV can be tested at: the hasher saves the state before each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TestStep {
	At58,
	At65,
}

impl TestStep {
	pub(crate) const fn step(self) -> usize {
		match self {
			TestStep::At58 => 58,
			TestStep::At65 => 65,
		}
	}
}

/// One DV, ready for the test: its test step, and the XOR difference it puts between the two blocks'
/// expanded messages.
#[derive(Clone, Copy)]
pub(crate) struct Vector {
	pub(crate) test: TestStep,
	pub(crate) dw: Expanded,
}

use Family::{One, Two};
use TestStep::{At58, At65};

/// The set, in the order of the spec's table. The order is ours; nothing observable depends on it.
pub(crate) const NAMES: [(Family, i32, u32, TestStep); COUNT] = [
	(One, 43, 0, At58),
	(One, 44, 0, At58),
	(One, 45, 0, At58),
	(One, 46, 0, At58),
	(One, 46, 2, At58),
	(One, 47, 0, At58),
	(One, 47, 2, At58),
	(One, 48, 0, At58),
	(One, 48, 2, At58),
	(One, 49, 0, At58),
	(One, 49, 2, At58),
	(One, 50, 0, At65),
	(One, 50, 2, At65),
	(One, 51, 0, At65),
	(One, 51, 2, At65),
	(One, 52, 0, At65),
	(Two, 45, 0, At58),
	(Two, 46, 0, At58),
	(Two, 46, 2, At58),
	(Two, 47, 0, At58),
	(Two, 48, 0, At58),
	(Two, 49, 0, At58),
	(Two, 49, 2, At58),
	(Two, 50, 0, At65),
	(Two, 50, 2, At65),
	(Two, 51, 0, At65),
	(Two, 51, 2, At65),
	(Two, 52, 0, At65),
	(Two, 53, 0, At65),
	(Two, 54, 0, At65),
	(Two, 55, 0, At65),
	(Two, 56, 0, At65),
];

/// Every DV, derived at compile time.
pub(crate) static VECTORS: [Vector; COUNT] = build();

/// Where a DV sits in [`VECTORS`]; compilation fails if it isn't in the set.
pub(crate) const fn index(family: Family, k: i32, b: u32) -> usize {
	let mut n = 0;
	while n < COUNT {
		let (f, kk, bb, _) = NAMES[n];
		if f as u8 == family as u8 && kk == k && bb == b {
			return n;
		}
		n += 1;
	}
	panic!("not one of the 32 disturbance vectors");
}

const fn at(words: &Words, t: i32) -> u32 {
	words[(t - FIRST) as usize]
}

const fn set(words: &mut Words, t: i32, value: u32) {
	words[(t - FIRST) as usize] = value;
}

/// DV_t for t from −5 to 79: the window from the name, then the expansion relation forwards and backwards.
pub(crate) const fn words(family: Family, k: i32, b: u32) -> Words {
	let mut dv = [0; 85];
	set(&mut dv, k + 15, 1 << b);
	if let Two = family {
		let bit = 1 << ((b + 31) % 32);
		set(&mut dv, k + 1, bit);
		set(&mut dv, k + 3, bit);
	}
	let mut t = k + 16;
	while t < 80 {
		let word = (at(&dv, t - 3) ^ at(&dv, t - 8) ^ at(&dv, t - 14) ^ at(&dv, t - 16)).rotate_left(1);
		set(&mut dv, t, word);
		t += 1;
	}
	let mut t = k - 1;
	while t >= FIRST {
		let word = at(&dv, t + 16).rotate_right(1) ^ at(&dv, t + 13) ^ at(&dv, t + 8) ^ at(&dv, t + 2);
		set(&mut dv, t, word);
		t -= 1;
	}
	dv
}

/// The XOR difference between the expanded messages of the two blocks of a local-collision attack along `dv`: each
/// disturbance and its five corrections.
pub(crate) const fn message_difference(dv: &Words) -> Expanded {
	let mut dw = [0; 80];
	let mut t = 0;
	while t < 80 {
		let s = t as i32;
		dw[t] =
			at(dv, s) ^ at(dv, s - 1).rotate_left(5) ^ at(dv, s - 2) ^ at(dv, s - 3).rotate_left(30) ^ at(dv, s - 4).rotate_left(30) ^ at(dv, s - 5).rotate_left(30);
		t += 1;
	}
	dw
}

const fn build() -> [Vector; COUNT] {
	let mut out = [Vector { test: At58, dw: [0; 80] }; COUNT];
	let mut n = 0;
	while n < COUNT {
		let (family, k, b, test) = NAMES[n];
		let dv = words(family, k, b);
		// The test step must have no state difference: the five DV words before it are zero.
		let mut t = test.step() as i32 - 5;
		while t < test.step() as i32 {
			assert!(at(&dv, t) == 0, "a disturbance vector's test step has a state difference");
			t += 1;
		}
		out[n] = Vector { test, dw: message_difference(&dv) };
		n += 1;
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	fn expands(get: impl Fn(i32) -> u32, from: i32) -> bool {
		(from..80).all(|t| get(t) == (get(t - 3) ^ get(t - 8) ^ get(t - 14) ^ get(t - 16)).rotate_left(1))
	}

	#[test]
	fn every_vector_obeys_the_expansion() {
		for (v, &(family, k, b, _)) in VECTORS.iter().zip(&NAMES) {
			let dv = words(family, k, b);
			// From −5 + 16 on, every word is the expansion of the 16 before it.
			assert!(expands(|t| at(&dv, t), FIRST + 16), "{:?}({}, {}) words", family, k, b);
			assert!(expands(|t| v.dw[t as usize], 16), "{:?}({}, {}) message difference", family, k, b);
		}
	}

	#[test]
	fn the_window_is_the_name() {
		for &(family, k, b, _) in &NAMES {
			let dv = words(family, k, b);
			for t in k..k + 16 {
				let want = match (family, t - k) {
					(_, 15) => 1 << b,
					(Two, 1 | 3) => 1u32.rotate_right(1).rotate_left(b),
					_ => 0,
				};
				assert_eq!(at(&dv, t), want, "{:?}({}, {}) at {t}", family, k, b);
			}
		}
	}

	#[test]
	fn test_steps_have_no_state_difference() {
		for (v, &(family, k, b, _)) in VECTORS.iter().zip(&NAMES) {
			let dv = words(family, k, b);
			let i = v.test.step() as i32;
			assert!((i - 5..i).all(|t| at(&dv, t) == 0), "{:?}({}, {})", family, k, b);
		}
	}

	#[test]
	fn spot_values() {
		// DV, δW_0, δW_15, δW_79, DV_79, nonzero δW words.
		let spots = [
			(One, 43, 0, 0x0800_0000, 0x0800_0018, 0x8000_0599, 0x0000_0080, 68),
			(One, 52, 0, 0x0400_0010, 0x6000_0000, 0x8000_0012, 0x0000_0010, 68),
			(Two, 45, 0, 0xec00_0014, 0xb000_0004, 0x0000_0967, 0x0000_0028, 69),
			(Two, 52, 0, 0x0c00_0002, 0xb800_0010, 0x0000_0014, 0x0000_0012, 69),
			(Two, 56, 0, 0x2600_001a, 0x2c00_0004, 0xc000_0046, 0x0000_0002, 69),
		];
		for (family, k, b, dw0, dw15, dw79, dv79, nonzero) in spots {
			let v = &VECTORS[index(family, k, b)];
			assert_eq!([v.dw[0], v.dw[15], v.dw[79]], [dw0, dw15, dw79], "{family:?}({k}, {b})");
			assert_eq!(at(&words(family, k, b), 79), dv79, "{family:?}({k}, {b})");
			assert_eq!(v.dw.iter().filter(|w| **w != 0).count(), nonzero, "{family:?}({k}, {b})");
		}
	}
}
