# black-zlib

Deflate compression and decompression with **no dependencies**, in each of the wrappers
it's found in. Works on any platform; a sibling of
[black-serde](https://github.com/Brendan-Black/black-serde) and the compression under
black-png. Written from the RFCs (1950, 1951 and 1952).

| Module | What it does |
| --- | --- |
| `deflate` | Raw deflate data (RFC 1951), as zip stores it: `deflate` and `inflate` |
| `zlib` | zlib streams (RFC 1950), as PNG stores its pixels and git its objects: `compress` and `decompress`, checking the Adler-32; `decompress_counted` also says where the stream ended, for formats like git's packs that put streams back to back without recording their lengths; `decompress_prefix` stops once it has the start of the data; `Compressor` and `Decompressor` do the same a piece at a time, in bounded memory, for data that is large or still arriving |
| `gzip` | gzip data (RFC 1952), as `.gz` files and HTTP `Content-Encoding: gzip` use: `compress` and `decompress`, reading every header field and several members in a row, checking each CRC-32 and length |
| `checksum` | CRC-32 and Adler-32, whole or continued over pieces |

Compression takes a `Level` on the 0 to 9 scale git's `core.compression` uses, or
`Level::DEFAULT` (git's −1). `Level::new` refuses anything else. Level 0 stores the data
uncompressed; 1 is the quickest and 9 the smallest. What each level does (how far it
searches for repeats, and when it holds a match back to look for a longer one) was chosen
by this crate's own benchmark over a fixed corpus, against git's sizes and speed (see Levels). The zlib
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

## Levels

Each level's settings were chosen by `src/benchmark.rs` (`cargo test --release --lib benchmark
-- --ignored --nocapture --test-threads 1`). It compresses a fixed corpus as git's loose
objects (source code and prose of our own and a small executable, committed under
`bench/corpus`, and generated JSON, CSV, a PNG, zeros, random bytes and a 6 MiB log:
113 files, 12,240,484 bytes), and compares the total size and the time to compress and
write the objects with the reference git's (`core.looseCompression=N hash-object -w`, less
the same without `-w`). For each level it takes, of the settings no bigger than the level
below's, the smallest within 5 % of git's size (levels 1 to 3) or 3 % (4 to 9) that is
quicker than git. The default is level 6, the knee of size against time.

Measured 2026-12-13 on an AMD Ryzen 9 9900X under WSL2 (Linux 6.18), against git 2.47.3;
each time the least of five runs. The sizes are of 2026-12-30, after a few lines of the corpus changed:

| Level | git bytes | our bytes | ours / git | git MB/s | our MB/s | ours / git |
|---|---|---|---|---|---|---|
| 0 | 12244550 | 12243730 | 1.000 | 383.4 | 1074.5 | 2.80 |
| 1 | 4571645 | 4483373 | 0.981 | 132.8 | 144.4 | 1.09 |
| 2 | 4429365 | 4405575 | 0.995 | 125.4 | 135.7 | 1.08 |
| 3 | 4331906 | 4292534 | 0.991 | 104.4 | 118.8 | 1.14 |
| 4 | 4221843 | 4259163 | 1.009 | 98.2 | 108.8 | 1.11 |
| 5 | 4070363 | 4167458 | 1.024 | 77.9 | 88.7 | 1.14 |
| 6 | 4030767 | 4110375 | 1.020 | 63.6 | 76.4 | 1.20 |
| 7 | 3982608 | 4069048 | 1.022 | 52.0 | 61.0 | 1.17 |
| 8 | 3969640 | 4038647 | 1.017 | 35.5 | 41.6 | 1.17 |
| 9 | 3969297 | 4038647 | 1.017 | 34.4 | 41.6 | 1.21 |

Levels 8 and 9 have the same settings: nothing deeper stayed quicker than git at level 9.

## Decompression speed

`benchmark::decompress`, run the same way, prints how fast streams of each size decompress. The
table compares with zlib 1.3.1 (Debian's library, called with `inflateInit`, one `inflate` and
`inflateEnd` for each stream) and with version 0.3.0, on one thread of the same machine, 2026-12-29:
the least CPU time of many rounds, the three taken in turn. The pack is that of a generated
repository of 100,000 commits.

| Streams | count | mean bytes, decompressed | 0.3.0 ns | ours ns | zlib ns | ours / zlib |
|---|---|---|---|---|---|---|
| all entries of a git pack | 401038 | 136 | 780 | 439 | 661 | 0.66 |
| its commits | 100000 | 315 | 2264 | 1274 | 1907 | 0.67 |
| its deltas | 295735 | 44 | 178 | 113 | 160 | 0.70 |
| corpus files under 4 KiB | 62 | 1352 | 6194 | 2636 | 5123 | 0.51 |
| corpus files of 4 to 64 KiB | 42 | 20976 | 53076 | 25385 | 47993 | 0.53 |
| the 6 MiB log | 1 | 6291488 | 11774173 | 6469485 | 9744017 | 0.66 |

## Tests

`cargo test` runs everywhere. The decoder is checked against a plain one that reads a bit and writes a
byte at a time (`src/plain.rs`), on generated streams of every shape, good, damaged, cut short and
bounded. `tests/gzip_crosscheck.rs` also checks this crate against the
system's `gzip` both ways, and skips itself where gzip isn't installed (as on Windows).
`tests/git_crosscheck.rs` checks the zlib module against git's loose objects: git's at every
level must decompress here, and git must read and `fsck` the streams compressed here. It
skips itself where git isn't installed. Run it with `-- --nocapture` to print our sizes
against git's at each level.
`tests/incremental.rs` checks that the piecewise codec agrees with the whole-buffer one, however the input is cut.
They also run on Windows (from WSL, cross-build them with [cargo-xwin](https://github.com/rust-cross/cargo-xwin) and run them there).

## Likeness to libdeflate

The decompressor's decoding tables and fast loop, new in version 0.4.0, resemble those of
[libdeflate](https://github.com/ebiggers/libdeflate) in several details. They were written with an AI
model, Claude. It didn't open libdeflate's source for this, but it may know it from its training, so the
likeness may not be chance, and libdeflate is credited here. It is under the MIT license; this is its
notice in full:

```text
Copyright 2016 Eric Biggers
Copyright 2024 Google LLC

Permission is hereby granted, free of charge, to any person
obtaining a copy of this software and associated documentation files
(the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of the Software,
and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS
BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN
ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## License

MIT. See [LICENSE](LICENSE).
