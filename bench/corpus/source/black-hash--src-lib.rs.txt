//! Hash functions with no dependencies: the two git names its objects with, and room for more.
//!
//! - [`Sha1`]: SHA-1 (FIPS 180-4).
//! - [`Sha1Checked`]: SHA-1 that detects the known collision attacks (SHAttered, SHA-mbles) and refuses data built
//!   with them, as git hashes objects. Written from Marc Stevens and Dan Shumow's papers; the error carries the plain
//!   SHA-1 and the offset of the block that completes the attack.
//! - [`Sha256`]: SHA-256 (FIPS 180-4).
//!
//! Each has inherent methods with the natural signatures, and implements [`Hasher`] for code that works with any
//! algorithm, such as a git object ID that may be SHA-1 or SHA-256.
//!
//! ```
//! use black_hash::{Sha1, Sha1Checked, Sha256};
//!
//! assert_eq!(Sha1::digest(b"abc")[..4], [0xa9, 0x99, 0x3e, 0x36]);
//! assert_eq!(Sha256::digest(b"abc")[..4], [0xba, 0x78, 0x16, 0xbf]);
//!
//! let mut h = Sha1Checked::new();
//! h.update(b"a");
//! h.update(b"bc");
//! assert_eq!(h.finish()?, Sha1::digest(b"abc"));
//! # Ok::<(), black_hash::Collision>(())
//! ```
//!
//! There is no `unsafe` code. Hardware-accelerated SHA-1 and SHA-256 (x86 SHA extensions, ARMv8 crypto) will need
//! it; when they come, they will be the only `unsafe` in the crate, each block saying why it is sound.

#![forbid(unsafe_code)]

mod block;
mod collision;
mod sha1;
mod sha256;

pub use collision::{Collision, NoPrefilter, Prefilter, Sha1Checked, Ubc};
pub use sha1::Sha1;
pub use sha256::Sha256;

/// A hash algorithm, for code that works with whichever one it is given.
///
/// `io::Write` feeds it data, so `std::io::copy(&mut file, &mut hasher)` hashes a file of any size.
pub trait Hasher: Clone + Default + std::io::Write {
	/// The digest: a byte array of [`Hasher::LEN`] bytes.
	type Digest: AsRef<[u8]> + Copy + Eq + std::hash::Hash + std::fmt::Debug;
	/// What [`Hasher::finish`] can find wrong with the data: [`std::convert::Infallible`] for an algorithm that accepts
	/// everything.
	type Error: std::error::Error;

	/// The algorithm's name, as git spells it in `extensions.objectFormat`: `sha1` or `sha256`.
	const NAME: &'static str;
	/// The digest's length in bytes.
	const LEN: usize;

	/// Feed it more data.
	fn update(&mut self, data: &[u8]);

	/// The digest of everything fed in.
	fn finish(self) -> Result<Self::Digest, Self::Error>;

	/// The digest of `data`, in one call.
	fn digest(data: &[u8]) -> Result<Self::Digest, Self::Error> {
		let mut h = Self::default();
		h.update(data);
		h.finish()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn hex(d: &[u8]) -> String {
		d.iter().map(|b| format!("{b:02x}")).collect()
	}

	/// The digest of `data` fed whole, and fed in pieces of each size; all must agree.
	fn in_pieces<H: Hasher>(data: &[u8]) -> String {
		let whole = hex(H::digest(data).expect("not an attack").as_ref());
		for size in [1, 7, 63, 64, 65] {
			let mut h = H::default();
			for piece in data.chunks(size) {
				h.update(piece);
			}
			assert_eq!(hex(h.finish().expect("not an attack").as_ref()), whole, "{} in pieces of {size}", H::NAME);
		}
		whole
	}

	#[test]
	fn fips_180_examples_whole_and_in_pieces() {
		let million = vec![b'a'; 1_000_000];
		let examples: [(&[u8], &str, &str); 4] = [
			(b"", "da39a3ee5e6b4b0d3255bfef95601890afd80709", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
			(b"abc", "a9993e364706816aba3e25717850c26c9cd0d89d", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
			(
				b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
				"84983e441c3bd26ebaae4aa1f95129e5e54670f1",
				"248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
			),
			(&million, "34aa973cd4c4daa4f61eeb2bdbad27316534016f", "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"),
		];
		for (data, sha1, sha256) in examples {
			assert_eq!(in_pieces::<Sha1>(data), sha1);
			assert_eq!(in_pieces::<Sha1Checked>(data), sha1);
			assert_eq!(in_pieces::<Sha1Checked<NoPrefilter>>(data), sha1);
			assert_eq!(in_pieces::<Sha256>(data), sha256);
		}
	}
}
