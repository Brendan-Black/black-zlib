//! Deflate compression and decompression, with no dependencies, in each of the wrappers
//! it's found in:
//!
//! - [`deflate`]: raw deflate data (RFC 1951), as zip stores it.
//! - [`zlib`]: zlib streams (RFC 1950), as PNG stores its pixels.
//! - [`gzip`]: gzip files (RFC 1952), as `.gz` files and HTTP `Content-Encoding: gzip` use.
//! - [`checksum`]: CRC-32 and Adler-32.
//!
//! Compression takes a [`Level`] on the 0 to 9 scale git's config uses, or the default.
//! Decompression takes a size limit, and refuses damaged data with an [`Error`] that says what
//! kind of damage it is.
//!
//! ```
//! use black_zlib::{Level, gzip};
//!
//! let packed = gzip::compress(b"hello hello hello", Level::DEFAULT);
//! assert_eq!(gzip::decompress(&packed, 1 << 20)?, b"hello hello hello");
//! # Ok::<(), black_zlib::Error>(())
//! ```

#[cfg(test)]
mod benchmark;
mod bits;
pub mod checksum;
pub mod deflate;
mod error;
pub mod gzip;
mod huffman;
mod inflate;
mod output;
#[cfg(test)]
mod plain;
pub mod zlib;

pub use deflate::Level;
pub use error::{Check, Error, Fault, Result, Unsupported};
