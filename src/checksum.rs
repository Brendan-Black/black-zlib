//! The checksums the formats use: CRC-32 (gzip, zip and PNG) and Adler-32 (zlib).

const fn crc_table() -> [u32; 256] {
	let mut table = [0u32; 256];
	let mut n = 0;
	while n < 256 {
		let mut c = n as u32;
		let mut k = 0;
		while k < 8 {
			c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
			k += 1;
		}
		table[n] = c;
		n += 1;
	}
	table
}

static CRC_TABLE: [u32; 256] = crc_table();

/// CRC-32 (the ISO-HDLC one gzip, zip and PNG use) of `data`.
pub fn crc32(data: &[u8]) -> u32 {
	crc32_update(0, data)
}

/// Continue a CRC-32: `crc32_update(crc32(a), b) == crc32(a ++ b)`.
pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
	let mut c = !crc;
	for &b in data {
		c = CRC_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
	}
	!c
}

/// Adler-32's two sums are kept modulo this, the largest prime below 2^16 (RFC 1950 §8.2).
const ADLER_MODULUS: u32 = 65_521;

/// The most the second sum can reach after `n` bytes summed without reducing, starting
/// from reduced sums (at most `ADLER_MODULUS − 1` each). The first sum grows by at most 255
/// a byte; the second adds the first after each byte, so it grows by at most
/// `(ADLER_MODULUS − 1) + 255 k` at the k-th byte. The first sum's bound is smaller.
const fn adler_bound(n: u64) -> u64 {
	let reduced = ADLER_MODULUS as u64 - 1;
	(n + 1) * reduced + 255 * n * (n + 1) / 2
}

/// How many bytes Adler-32 sums before reducing: the largest block whose bound fits the
/// 32-bit sums.
const ADLER_BLOCK: usize = {
	let mut n = 0;
	while adler_bound(n + 1) <= u32::MAX as u64 {
		n += 1;
	}
	n as usize
};

/// Adler-32 of `data`.
pub fn adler32(data: &[u8]) -> u32 {
	adler32_update(1, data)
}

/// Continue an Adler-32: `adler32_update(adler32(a), b) == adler32(a ++ b)`.
pub fn adler32_update(adler: u32, data: &[u8]) -> u32 {
	// Reduced first, so the block bound holds even for a value that was never an Adler-32.
	let (mut a, mut b) = ((adler & 0xFFFF) % ADLER_MODULUS, (adler >> 16) % ADLER_MODULUS);
	for block in data.chunks(ADLER_BLOCK) {
		for &x in block {
			a += u32::from(x);
			b += a;
		}
		a %= ADLER_MODULUS;
		b %= ADLER_MODULUS;
	}
	b << 16 | a
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn known_values() {
		assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
		assert_eq!(crc32(b""), 0);
		assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
		assert_eq!(adler32(b""), 1);
	}

	#[test]
	fn the_adler_block_is_the_largest_that_fits() {
		assert_eq!(ADLER_BLOCK, 5552);
		assert_eq!(adler_bound(5552), 4_294_690_200);
		assert_eq!(adler_bound(5553), 4_296_171_735);
		assert!(adler_bound(ADLER_BLOCK as u64) <= u64::from(u32::MAX));
		assert!(adler_bound(ADLER_BLOCK as u64 + 1) > u64::from(u32::MAX));
	}

	/// Adler-32 reduced after every byte, which can't overflow.
	fn adler32_slow(data: &[u8]) -> u32 {
		let (mut a, mut b) = (1u32, 0u32);
		for &x in data {
			a = (a + u32::from(x)) % ADLER_MODULUS;
			b = (b + a) % ADLER_MODULUS;
		}
		b << 16 | a
	}

	#[test]
	fn runs_of_the_largest_byte_agree_with_reducing_every_byte() {
		let n = ADLER_BLOCK;
		for len in [n - 1, n, n + 1, 3 * n + 7, 100_000] {
			let data = vec![0xFF; len];
			assert_eq!(adler32(&data), adler32_slow(&data), "{len} bytes");
		}
	}

	#[test]
	fn continues_over_pieces() {
		let data: Vec<u8> = (0..30_000u32).map(|i| (i * 7 + i / 100) as u8).collect();
		for cut in [0, 1, 5552, 12_345, 30_000] {
			let (a, b) = data.split_at(cut);
			assert_eq!(adler32_update(adler32(a), b), adler32(&data), "Adler-32 cut at {cut}");
			assert_eq!(crc32_update(crc32(a), b), crc32(&data), "CRC-32 cut at {cut}");
		}
		assert_eq!(crc32_update(crc32(b"1234"), b"56789"), 0xCBF4_3926);
	}
}
