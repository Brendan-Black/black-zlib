use std::fmt;

/// Why compressed data couldn't be decompressed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
	/// The data breaks its format. `offset` is the input byte where the fault was found.
	Corrupt { offset: usize, fault: Fault },
	/// The input ended before the data did. `len` is how many bytes there were.
	CutShort { len: usize },
	/// A check value stored with the data doesn't match the data.
	Mismatch { check: Check, stored: u32, computed: u32 },
	/// Decoding would produce more than the caller allowed.
	TooLarge { limit: usize },
	/// Valid data that needs something this crate doesn't do.
	Unsupported(Unsupported),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What is wrong with corrupt data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Fault {
	/// A zlib or gzip header names a compression method other than deflate.
	UnknownMethod,
	/// A zlib header asks for a window larger than 32 KiB.
	WindowTooLarge,
	/// A zlib header's two bytes aren't a multiple of 31.
	HeaderCheck,
	/// gzip data doesn't start with gzip's two identifying bytes.
	NotGzip,
	/// A gzip header sets a flag the format reserves.
	ReservedFlag,
	/// A deflate block of type 3.
	ReservedBlockType,
	/// A stored block's length and its complement disagree.
	StoredLengthCheck,
	/// A dynamic block declares more than 286 literal/length or 30 distance codes.
	TooManyCodes,
	/// A dynamic block repeats the previous code length before there is one.
	RepeatWithNoLength,
	/// A dynamic block's code lengths run past the number it declared.
	LengthsOverrun,
	/// A dynamic block gives the end-of-block symbol no code.
	NoEndOfBlock,
	/// Code lengths that need more bit patterns than there are.
	OverSubscribedCode,
	/// Code lengths that leave bit patterns unused, where the format doesn't allow it.
	IncompleteCode,
	/// Input bits that are no code of the block's Huffman code.
	UnknownCode,
	/// A literal/length symbol of 286 or 287, or a distance symbol of 30 or 31.
	InvalidSymbol,
	/// A repeat that reaches back before the first byte of output.
	DistanceBeforeStart,
}

/// Which check value didn't match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Check {
	/// A zlib stream's Adler-32.
	Adler32,
	/// A gzip member's CRC-32.
	Crc32,
	/// A gzip member's length, modulo 2^32 (ISIZE).
	Length,
	/// A gzip header's own check (FHCRC): the low 16 bits of its CRC-32.
	HeaderCrc,
}

/// What valid data needs that this crate doesn't do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Unsupported {
	/// A zlib stream that needs a preset dictionary (FDICT).
	PresetDictionary,
}

impl Error {
	pub(crate) fn corrupt(offset: usize, fault: Fault) -> Self {
		Error::Corrupt { offset, fault }
	}
}

impl fmt::Display for Error {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Error::Corrupt { offset, fault } => write!(f, "compressed data is corrupt at byte {offset}: {fault}"),
			Error::CutShort { len } => write!(f, "compressed data ends early, after {len} bytes"),
			Error::Mismatch { check, stored, computed } => write!(f, "compressed data fails its {check} check: stored {stored:08x}, computed {computed:08x}"),
			Error::TooLarge { limit } => write!(f, "compressed data expands past the {limit} bytes expected"),
			Error::Unsupported(what) => write!(f, "unsupported compressed data: {what}"),
		}
	}
}

impl fmt::Display for Fault {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Fault::UnknownMethod => "unknown compression method",
			Fault::WindowTooLarge => "window larger than 32 KiB",
			Fault::HeaderCheck => "header check failed",
			Fault::NotGzip => "not gzip data",
			Fault::ReservedFlag => "reserved header flag set",
			Fault::ReservedBlockType => "reserved block type",
			Fault::StoredLengthCheck => "stored block length check failed",
			Fault::TooManyCodes => "too many codes",
			Fault::RepeatWithNoLength => "repeat with no length before it",
			Fault::LengthsOverrun => "code lengths run past the end",
			Fault::NoEndOfBlock => "no end-of-block code",
			Fault::OverSubscribedCode => "over-subscribed code",
			Fault::IncompleteCode => "incomplete code",
			Fault::UnknownCode => "bits that are no code",
			Fault::InvalidSymbol => "invalid symbol",
			Fault::DistanceBeforeStart => "distance before the start of the data",
		})
	}
}

impl fmt::Display for Check {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Check::Adler32 => "Adler-32",
			Check::Crc32 => "CRC-32",
			Check::Length => "length",
			Check::HeaderCrc => "header CRC",
		})
	}
}

impl fmt::Display for Unsupported {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Unsupported::PresetDictionary => "needs a preset dictionary",
		})
	}
}

impl std::error::Error for Error {}
