//! Collision-detecting SHA-1: SHA-1 that refuses data built as half of a known collision attack.
//!
//! Written from Marc Stevens, "Counter-cryptanalysis" (CRYPTO 2013), and Marc Stevens and Dan Shumow, "Speeding up
//! detection of SHA-1 collision attacks using unavoidable attack conditions" (USENIX Security 2017).
//!
//! Every practical collision attack on SHA-1 ends with a near-collision block built along one of 32 disturbance
//! vectors. Along a vector, the attacker's two blocks differ by a known XOR in their expanded messages, and their
//! states are equal at the vector's test step. So for each block, and each vector, the hasher builds the partner
//! block, takes the state saved at the test step, runs backwards to the partner's input chaining value and forwards to
//! its output. If the partner's output equals this block's, the two collide: the data is half of an attack.

mod prefilter;
mod vectors;

use std::fmt;

pub use prefilter::{NoPrefilter, Prefilter, Ubc};

use crate::Hasher;
use crate::block::{BLOCK, Blocks};
use crate::sha1::{self, Expanded, INITIAL, LEN, State};
use vectors::{TestStep, VECTORS, Vector};

/// The data is half of a SHA-1 collision attack. Carries what a message needs: the data's plain SHA-1, and where the
/// first block that completes an attack starts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Collision {
	digest: [u8; LEN],
	offset: u64,
}

impl Collision {
	/// The plain SHA-1 of all the data: what [`crate::Sha1`] gives, and the same for both halves of the pair.
	pub fn digest(&self) -> [u8; LEN] {
		self.digest
	}

	/// The byte offset, from the first byte hashed, of the first block that completes an attack. Padding counts, so it
	/// is a multiple of 64.
	pub fn offset(&self) -> u64 {
		self.offset
	}
}

impl fmt::Display for Collision {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		write!(f, "the data is half of a SHA-1 collision attack (the block at byte {} completes one); its SHA-1 is ", self.offset)?;
		self.digest.iter().try_for_each(|b| write!(f, "{b:02x}"))
	}
}

impl std::error::Error for Collision {}

/// SHA-1 that detects the known collision attacks (SHAttered, SHA-mbles) and refuses data built with them, as git
/// hashes objects. For any other data the digest is SHA-1's.
///
/// `F` chooses the [`Prefilter`]: [`Ubc`] by default, or [`NoPrefilter`] through [`Sha1Checked::with_prefilter`]. The
/// results are the same; only the speed differs.
#[derive(Clone)]
pub struct Sha1Checked<F = Ubc> {
	state: State,
	blocks: Blocks,
	filter: F,
	/// Blocks compressed so far.
	compressed: u64,
	/// The offset of the first block found completing an attack.
	attack: Option<u64>,
}

impl Sha1Checked {
	/// A hasher with the default pre-filter, [`Ubc`].
	pub const fn new() -> Self {
		Self::with_prefilter(Ubc)
	}

	/// The digest of `data`, in one call.
	pub fn digest(data: &[u8]) -> Result<[u8; LEN], Collision> {
		let mut h = Self::new();
		h.update(data);
		h.finish()
	}
}

impl<F: Prefilter> Sha1Checked<F> {
	/// A hasher with the pre-filter `filter`: `Sha1Checked::with_prefilter(NoPrefilter)` tests every block against
	/// every vector.
	pub const fn with_prefilter(filter: F) -> Self {
		Self { state: INITIAL, blocks: Blocks::new(), filter, compressed: 0, attack: None }
	}

	/// Feed it more data.
	pub fn update(&mut self, data: &[u8]) {
		let Self { state, blocks, filter, compressed, attack } = self;
		blocks.update(data, |block| compress(state, block, filter, compressed, attack));
	}

	/// The digest of everything fed in, or the refusal if any block completed an attack.
	pub fn finish(self) -> Result<[u8; LEN], Collision> {
		let Self { mut state, blocks, filter, mut compressed, mut attack } = self;
		blocks.finish(|block| compress(&mut state, block, &filter, &mut compressed, &mut attack));
		let digest = sha1::to_bytes(&state);
		match attack {
			Some(offset) => Err(Collision { digest, offset }),
			None => Ok(digest),
		}
	}
}

impl<F: Prefilter + Clone + Default> Hasher for Sha1Checked<F> {
	type Digest = [u8; LEN];
	type Error = Collision;
	const NAME: &'static str = "sha1";
	const LEN: usize = LEN;

	fn update(&mut self, data: &[u8]) {
		Sha1Checked::update(self, data);
	}

	fn finish(self) -> Result<[u8; LEN], Collision> {
		Sha1Checked::finish(self)
	}
}

impl<F: Prefilter + Default> Default for Sha1Checked<F> {
	fn default() -> Self {
		Self::with_prefilter(F::default())
	}
}

impl<F: Prefilter> std::io::Write for Sha1Checked<F> {
	fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
		self.update(buf);
		Ok(buf.len())
	}

	fn flush(&mut self) -> std::io::Result<()> {
		Ok(())
	}
}

/// Compress one block, as plain SHA-1 does, and note its offset if it is the first to complete an attack.
fn compress(state: &mut State, block: &[u8; BLOCK], filter: &impl Prefilter, compressed: &mut u64, attack: &mut Option<u64>) {
	let w = sha1::expand(block);
	if compress_checked(state, &w, filter) && attack.is_none() {
		*attack = Some(*compressed * BLOCK as u64);
	}
	*compressed += 1;
}

/// The states before the two test steps.
struct Saved {
	at58: State,
	at65: State,
}

impl Saved {
	fn before(&self, test: TestStep) -> State {
		match test {
			TestStep::At58 => self.at58,
			TestStep::At65 => self.at65,
		}
	}
}

/// Compress the expanded block `w` into the chaining value `ihv`, and say whether it completes an attack along any of
/// the vectors `filter` leaves.
fn compress_checked(ihv: &mut State, w: &Expanded, filter: &impl Prefilter) -> bool {
	let mut s = *ihv;
	sha1::steps(&mut s, w, 0..58);
	let at58 = s;
	sha1::steps(&mut s, w, 58..65);
	let at65 = s;
	sha1::steps(&mut s, w, 65..80);
	sha1::add(ihv, &s);
	let saved = Saved { at58, at65 };
	let mut left = filter.candidates(w);
	while left != 0 {
		let n = left.trailing_zeros() as usize;
		left &= left - 1;
		if partner_collides(&VECTORS[n], w, &saved, ihv) {
			return true;
		}
	}
	false
}

/// Whether the partner of block `w` along vector `v`, run from the state this block had at the test step, has the
/// same output `out`.
fn partner_collides(v: &Vector, w: &Expanded, saved: &Saved, out: &State) -> bool {
	let mut partner = *w;
	for (word, d) in partner.iter_mut().zip(&v.dw) {
		*word ^= d;
	}
	let i = v.test.step();
	let start = saved.before(v.test);
	let mut input = start;
	for t in (0..i).rev() {
		sha1::step_back(&mut input, &partner, t);
	}
	let mut output = start;
	sha1::steps(&mut output, &partner, i..80);
	sha1::add(&mut input, &output);
	input == *out
}

#[cfg(test)]
mod tests;
