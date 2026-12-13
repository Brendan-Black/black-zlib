# black-zlib

Deflate compression and decompression with **no dependencies**, in each of the wrappers
it's found in. Works on any platform; a sibling of
[black-serde](https://github.com/Brendan-Black/black-serde) and the compression under
black-png. Written from the RFCs (1950, 1951 and 1952).

| Module | What it does |
| --- | --- |
| `deflate` | Raw deflate data (RFC 1951), as zip stores it: `deflate` and `inflate` |
| `zlib` | zlib streams (RFC 1950), as PNG stores its pixels and git its objects: `compress` and `decompress`, checking the Adler-32; `decompress_counted` also says where the stream ended, for formats like git's packs that put streams back to back without recording their lengths; `decompress_prefix` stops once it has the start of the data |
| `gzip` | gzip data (RFC 1952), as `.gz` files and HTTP `Content-Encoding: gzip` use: `compress` and `decompress`, reading every header field and several members in a row, checking each CRC-32 and length |
| `checksum` | CRC-32 and Adler-32, whole or continued over pieces |

Compression takes a `Level` on the 0 to 9 scale git's `core.compression` uses, or
`Level::DEFAULT` (git's −1). `Level::new` refuses anything else. Level 0 stores the data
uncompressed; 1 is the quickest and 9 the smallest. What each level does (how far it
searches for repeats, and when it holds a match back to look for a longer one) was chosen
by this crate's own benchmark over a fixed corpus, against git's sizes and speed. The zlib
header's FLEVEL and the gzip header's XFL say the level by RFC 1950's and RFC 1952's
meanings. The same data at the same level always compresses to the same bytes.

Every decompression call takes a size limit, so damaged or hostile data can't exhaust
memory. Damaged data is an error, never a panic, and the error says which kind: corrupt
(with the byte and the fault), cut short, a check value that doesn't match, over the limit,
or unsupported (a zlib stream that needs a preset dictionary).

```rust
use black_zlib::{Level, gzip};

let packed = gzip::compress(b"hello hello hello", Level::DEFAULT);
assert_eq!(gzip::decompress(&packed, 1 << 20)?, b"hello hello hello");
```

## Tests

`cargo test` runs everywhere. `tests/gzip_crosscheck.rs` also checks this crate against the
system's `gzip` both ways, and skips itself where gzip isn't installed (as on Windows).
`tests/git_crosscheck.rs` checks the zlib module against git's loose objects: git's at every
level must decompress here, and git must read and `fsck` the streams compressed here. It
skips itself where git isn't installed. Run it with `-- --nocapture` to print our sizes
against git's at each level.
They also run on Windows (from WSL, cross-build them with [cargo-xwin](https://github.com/rust-cross/cargo-xwin) and run them there).

## License

MIT. See [LICENSE](LICENSE).
