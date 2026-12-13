# Spec: compression

No code, no pseudocode, no identifiers from git's or zlib's source.

Sources: RFC 1950 (zlib format), RFC 1951 (deflate), RFC 1952 (gzip); black-box runs of the reference git 2.47.3 and
of `gzip`.

## 1. Purpose and boundary

This module is the compression codec behind seam S001 (Compression codec), and the corrections to the black-zlib
sibling crate (`/home/sy/github/rust/black-zlib`) that make it a clean implementation of the RFCs.

It covers:

- zlib streams (RFC 1950 around RFC 1951 deflate data), which hold loose objects, pack entries and binary patches;
- decompressing with a count of the input bytes the stream used, since a pack does not record where an entry's stream
  ends;
- decompressing only a prefix, enough to read a header at the start of a large stream;
- compression levels −1 and 0 to 9, and the config keys that choose them;
- gzip (RFC 1952), for `archive --format=tar.gz` (M9) and gzip-encoded HTTP bodies (M8).

It stops at:

- what the decompressed bytes mean (object headers, sizes, the trailing-bytes check on loose objects): the objects
  spec;
- pack entry headers and deltas: the packs spec (M3);
- the base-85 wrapping of binary patches: the diff and apply specs.

**Output need not match zlib's bytes.** Any valid stream that decompresses to the same bytes is correct. Loose objects
and packs are compared by content, never byte for byte (the harness compares packs by content; the reference's
byte-for-byte pack test is out of scope).

## 2. Observable interface

### 2.1 Config keys and options

| Key or option | Values | Default | Governs |
|---|---|---|---|
| `core.compression` | −1, 0 to 9 | −1 | the default for the two below |
| `core.looseCompression` | −1, 0 to 9 | `core.compression` if set, else 1 | loose objects |
| `pack.compression` | −1, 0 to 9 | `core.compression` if set, else −1 | pack entries |
| `archive -0` … `-9` | 0 to 9 | the codec's default | `tar.gz` and `zip` archives (M9) |

- −1 means "the codec's default level", which is ours to choose (section 4, B14). 0 stores the data without
  compressing it; 1 is the quickest and 9 the smallest.
- `core.looseCompression` wins over `core.compression` whichever order they appear in.
- The values are checked when the config is read, even by commands that will not compress: the reference refuses
  `pack.compression=11` while running `hash-object`.

Observed at the reference (the first two bytes of the loose object written for `hello`):

```text
config                                            first bytes of the loose object
(none)                                            78 01
-c core.compression=9                             78 da
-c core.looseCompression=0 -c core.compression=9  78 01
-c core.compression=9 -c core.looseCompression=0  78 01
-c pack.compression=9                             78 01
```

Out-of-range and malformed values:

```text
$ printf 'hello\n' | git -c core.compression=10 hash-object -w --stdin
fatal: bad zlib compression level 10
$ printf 'hello\n' | git -c core.compression=-2 hash-object -w --stdin
fatal: bad zlib compression level -2
$ printf 'a\n' | git -c pack.compression=11 hash-object -w --stdin
fatal: bad pack compression level 11
$ printf 'hello\n' | git -c core.compression=x hash-object -w --stdin
fatal: bad numeric config value 'x' for 'core.compression': invalid unit
```

All exit 128. We report an out-of-range level with E01009; a value that is not a number is the config spec's numeric
error.

Pack size by level, for a blob of 2,000,000 spaces (the reference script for pack compression checks only "under
100,000 bytes" or "at least 100,000 bytes"):

```text
$ git pack-objects pack < oid                                  1998 bytes
$ git -c core.compression=0 pack-objects pack < oid             2000197 bytes
$ git -c pack.compression=0 pack-objects pack < oid             2000197 bytes
$ git -c core.compression=0 -c pack.compression=9 pack-objects  1998 bytes
```

### 2.2 Damaged streams, as the reference reports them

A loose object of 32 bytes, damaged four ways:

```text
cut to 20 bytes       fatal: unable to stream <id> to stdout                               exit 128
last byte changed     error: inflate: data stream error (incorrect data check)
                      fatal: unable to stream <id> to stdout                               exit 128
not zlib at all       error: inflate: data stream error (incorrect header check)
                      error: unable to unpack <id> header
                      fatal: Not a valid object name <id>                                  exit 128
3 bytes appended      cat-file prints the content, exit 0; fsck reports garbage at the end of the object
```

Our wording differs (section 6); the exit codes and the outcome (refused or not) match. The trailing-bytes rule is the
objects spec's; the codec makes it possible by reporting how many input bytes the stream used.

### 2.3 gzip headers, as the reference writes them for `archive --format=tar.gz`

```text
default   1f 8b 08 00 00 00 00 00 00 03
-9        1f 8b 08 00 00 00 00 00 02 03
-1        1f 8b 08 00 00 00 00 00 04 03
```

That is: no flags, modification time 0, XFL 2 for the smallest level and 4 for the quickest, OS 3 (Unix). Ours need
not match (B17). `archive -10` fails at the reference with exit 128.

## 3. Formats

### 3.1 zlib stream (RFC 1950)

| Offset | Size | Field | Rule |
|---|---|---|---|
| 0 | 1 | CMF | low 4 bits CM = 8 (deflate); high 4 bits CINFO = log2(window) − 8, at most 7 |
| 1 | 1 | FLG | bits 0–4 FCHECK, bit 5 FDICT, bits 6–7 FLEVEL |
| 2 | n | deflate data | RFC 1951 |
| 2 + n | 4 | ADLER32 | Adler-32 of the uncompressed data, big-endian |

- FCHECK makes the 16-bit number CMF × 256 + FLG a multiple of 31.
- FDICT set means a preset dictionary follows; git never writes one, and we refuse it (E01008).
- FLEVEL says how hard the compressor tried: 0 quickest, 1 fast, 2 default, 3 smallest and slowest. It is advice for
  someone deciding whether to recompress; decompression ignores it.
- We always write CMF 0x78 (deflate, 32 KiB window). With it the four FLEVEL values give FLG 0x01, 0x5E, 0x9C and 0xDA.

### 3.2 Deflate (RFC 1951), the parts the corrections touch

- Blocks: a 1-bit final flag and a 2-bit type (0 stored, 1 fixed Huffman codes, 2 dynamic Huffman codes, 3 reserved
  and an error).
- Bits are read from each byte starting at its least significant bit. Huffman codes are packed starting with the
  code's most significant bit; every other field starts with its least significant bit.
- A stored block: align to a byte, then LEN and NLEN (16 bits each, little-endian; NLEN is LEN's ones' complement),
  then LEN bytes.
- A dynamic block: HLIT + 257 literal/length code lengths (at most 286), HDIST + 1 distance code lengths (at most 30),
  and HCLEN + 4 code-length code lengths in the RFC's fixed order, then the lengths themselves, run-length coded with
  symbols 16 (repeat the previous length 3 to 6 times), 17 (3 to 10 zeros) and 18 (11 to 138 zeros).
- Symbols 286 and 287 of the literal/length alphabet, and 30 and 31 of the distance alphabet, never occur in valid
  data, even with the fixed codes.

### 3.3 Canonical Huffman codes (RFC 1951 §3.2.2)

Given a code length for each symbol of an alphabet (0 means the symbol is unused):

1. Count the codes of each length from 1 to 15.
2. The first code of length 1 is 0. The first code of each longer length L is (first code of length L − 1 plus the
   count of codes of length L − 1), doubled.
3. Give the symbols of each length consecutive codes, starting from that length's first code, in increasing symbol
   order.

The RFC's example, lengths (3, 3, 3, 3, 3, 2, 4, 4) for symbols A to H:

```text
A 010   B 011   C 100   D 101   E 110   F 00   G 1110   H 1111
```

**Completeness.** Sum 2^(15 − L) over every used symbol's length L:

- more than 2^15: over-subscribed, never valid;
- exactly 2^15: complete;
- less than 2^15: incomplete. Valid only for a literal/length or distance code with exactly one used symbol of length
  1 (the RFC's one-distance-code case), and for a distance code with no used symbols at all (a block of literals
  only). Every other incomplete code is refused, and the code-length code must always be complete.

**Bit order.** The decoder reads input least significant bit first, but each code arrives most significant bit first.
A table indexed by the next k input bits therefore holds each code with its bits reversed.

### 3.4 gzip member (RFC 1952)

| Offset | Size | Field | Ours |
|---|---|---|---|
| 0 | 2 | ID1 ID2 | 1f 8b |
| 2 | 1 | CM | 8 |
| 3 | 1 | FLG | 0 (we write no optional fields) |
| 4 | 4 | MTIME | 0 (archives are reproducible) |
| 8 | 1 | XFL | 4 for levels 0 and 1, 2 for level 9, else 0 (RFC 1952's meanings) |
| 9 | 1 | OS | 255 (unknown), the same on every platform (decided by the user) |
| 10 | n | deflate data | |
| 10 + n | 4 | CRC32 | of the uncompressed data, little-endian |
| 14 + n | 4 | ISIZE | uncompressed length modulo 2^32, little-endian |

On reading we accept every RFC 1952 header field (FTEXT, FHCRC, FEXTRA, FNAME, FCOMMENT) and several members in a
row, as `cat a.gz b.gz` makes.

## 4. Behaviour rules

### The codec (S001)

- **B1. Round trip.** Given any bytes and any level, when compressed and then decompressed, then the bytes come back.
- **B2. Reading any valid stream.** Given a zlib stream that any conforming compressor wrote (the reference git at
  every level, `gzip` at every level, the RFC examples), when decompressed, then it gives the right bytes. We read
  every block type, every valid code and every FLEVEL; CINFO up to 7.
- **B3. Consumed count.** Given a zlib stream followed by other bytes, when decompressed, then the result says how many
  input bytes the stream used, header and Adler-32 included, and does not read past them. Bytes after the stream are
  the caller's business.
- **B4. Prefix.** Given a zlib stream and a wanted length w, when a prefix is asked for, then at least the first w
  bytes of output come back (all of it if there are fewer), decompressing no further than needed; the Adler-32 is not
  checked because it is not reached. A stream cut short after enough output still gives its prefix.
- **B5. Maximum.** Given a maximum m, when decompressing would produce more than m bytes, then it stops with E01007 and
  has produced no more than m bytes. Callers pass the size an object's header announced, so a hostile stream cannot
  exhaust memory.
- **B6. Incremental (M3).** Scheduled for M3 (decided by the lead). Until then the codec works on whole buffers, and
  M1's streaming reads and writes (`objects.md` B34) hold the whole stream in memory without counting it against
  `GIT_ALLOC_LIMIT`, so nothing a user sees changes; only memory use grows with the blob. From M3: given input that
  arrives in pieces (a pack from the network, a large blob from disk), when fed
  to the decompressor, then it produces output in pieces, keeps its 32 KiB window between pieces, says when it needs
  more input, and says when the stream has ended and how many bytes of the last piece it used. Given input to compress
  in pieces, the compressor likewise produces its stream in pieces. Fed in any pieces, the results equal the whole-input
  results.
- **B7. Errors.** Given damaged input, when decompressing, then the result is one of: corrupt (E01004), cut short
  (E01005), checksum mismatch (E01006), over the maximum (E01007), unsupported (E01008); never a panic, and never output
  beyond the maximum.
- **B8. Determinism.** Given the same bytes and level, when compressed twice, on any platform, then the output is the
  same bytes. (Equality with zlib is not required; equality with ourselves is, so tests and pack checksums repeat.)

### Levels

- **B9.** Level 0 writes only stored blocks (each at most 65,535 bytes), searching for nothing.
- **B10.** Levels 1 to 9 trade time for size: as the level rises, output on the benchmark corpus does not grow and time
  does not fall (each within measurement noise, see correction 1).
- **B11.** A level outside −1 to 9 in config is refused with E01009 when the config is read (2.1). The codec's own
  interface takes only valid levels; the typed level value refuses others when it is made.
- **B12.** `core.looseCompression` defaults to `core.compression` if set, else 1; `pack.compression` defaults to
  `core.compression` if set, else −1.
- **B13.** The zlib header we write: CMF 0x78, FDICT 0, FCHECK correct, and FLEVEL by this mapping of RFC 1950's
  meanings onto our levels: 0 for levels 0 and 1 (quickest), 1 for 2 to 5 (fast), 2 for 6 to 8 and for the default
  level (default), 3 for 9 (smallest, slowest).
- **B14.** Level −1 means the default level: whichever of 1 to 9 our benchmark finds best on the corpus (correction 1),
  even if it differs from the reference's default and so changes default pack and loose sizes (decided by the user).
  Its FLEVEL is 2.

### gzip

- **B15.** Given bytes, when gzip-compressed, then the result is one member with the header of 3.4 and its CRC-32 and
  ISIZE.
- **B16.** Given gzip data, when decompressed, then each member's CRC-32 and ISIZE are checked (E01006 on mismatch),
  and several members are joined in order.
- **B17.** Archive output is compared with the reference's by its content after decompression, never byte for byte.

## 5. Edge cases and hostile input

- **Empty input:** compresses to a valid stream (one final block) and decompresses to nothing; Adler-32 of nothing is 1.
- **Sizes around the limits:** 1 byte; 65,535 and 65,536 bytes (a stored block's maximum); 32,768 and 32,769 bytes
  (the window); more than 32,768 distinct symbols in a block; matches at the 258-byte maximum length and at the
  32,768-byte maximum distance.
- **Pathological data:** all zeros (100,000 and 2,000,000 bytes), incompressible random data (stored blocks win),
  text, and alternations that make the matcher's chains long.
- **Truncation at every byte** of a valid stream: E01005 (or E01004 if the cut leaves something invalid); never a
  panic; never output beyond the maximum.
- **Empty input to the decompressor,** or only one header byte: E01005.
- **Header:** CM other than 8, CINFO above 7, a wrong FCHECK: E01004. FDICT set: E01008.
- **Block type 3:** E01004. **Stored block** with NLEN not the complement of LEN: E01004.
- **Dynamic block:** more than 286 literal/length or 30 distance codes; an over-subscribed or wrongly incomplete code
  (3.3); a repeat (symbol 16) with no previous length; repeats running past the number of lengths declared; no code for
  end-of-block (symbol 256): all E01004.
- **Data:** symbol 286 or 287; distance symbol 30 or 31; a distance symbol in a block whose distance code is empty; a
  distance reaching before the start of the output: all E01004.
- **Adler-32 or CRC-32 wrong:** E01006. **Adler-32 missing** (stream ends after the deflate data): E01005.
- **Decompression bombs:** a few hundred bytes that expand to gigabytes stop at the caller's maximum with E01007.
- **Hostile input to the compressor:** data built to make the match search slow (long runs of hash collisions) is
  bounded by the level's search depth; time per byte has a fixed ceiling at each level.

## 6. Messages and exit codes

| Code | When | Message (our wording) | Exit |
|---|---|---|---|
| E01004 | Compressed data is corrupt | `error[E01004]: compressed data is corrupt at byte <offset>: <detail>` | 128 |
| E01005 | Compressed data is cut short | `error[E01005]: compressed data ends early, after <n> bytes` | 128 |
| E01006 | Checksum mismatch | `error[E01006]: compressed data fails its <Adler-32 or CRC-32> check: stored <hex>, computed <hex>` | 128 |
| E01007 | Output over the stated maximum | `error[E01007]: compressed data expands past the <m> bytes expected` | 128 |
| E01008 | Unsupported zlib stream | `error[E01008]: unsupported zlib stream: <needs a preset dictionary, or method/window detail>` | 128 |
| E01009 | Compression level out of range | `error[E01009]: <key> is <value>, but a compression level must be -1 (the default) or 0 to 9` | 128 |

- `<detail>` names the fault in plain words: "reserved block type", "stored block length check failed",
  "over-subscribed code", "incomplete code", "no end-of-block code", "invalid symbol", "distance before the start of
  the data".
- Callers add the object, pack or file the data came from (the objects and packs specs say how); the codec reports only
  what it knows.
- The exit codes match the reference's for the same failures (2.1, 2.2).

## 7. Seams

**S001 Compression codec** (approved, reshape). This spec's contract:

- compress bytes at a level (0 to 9, or the default) into one zlib stream; compress into a gzip member;
- decompress a zlib stream into bytes, with the count of input bytes used, never producing more than a stated maximum;
  decompress a prefix; decompress gzip data;
- all of these whole, and from M3 incrementally (B6);
- errors: corrupt, cut short, checksum mismatch, over the maximum, unsupported (B7);
- invariant: decompressing what was compressed gives the input back; output bytes need not equal any other
  compressor's.

The implementation is black-zlib. No test pseudo: the real codec is fast. Nothing else in this spec is a seam: the
level parameters and the Huffman decoder are concrete choices inside black-zlib.

## 8. Tests

### 8.1 The black-zlib corrections

Each correction says what the crate must do, then the tests that prove it. The crate stays MIT and keeps its name. Its
public interface may change where a correction needs it; its version says so.

#### Correction 1: level parameters of our own, chosen by benchmark

Today's level table was copied from zlib's. Delete it first, and do not consult zlib's numbers when replacing it.

- **What each level sets** (our names, see correction 4): how many earlier positions with the same starting bytes are
  examined for each position (the search depth); whether a match is held back by one byte to see if the next position
  gives a longer one, and up to what match length that is tried (the defer limit); and the match length at which the
  search stops early (the stop length). The crate may add other settings of its own if the benchmark shows a gain.
- **How they are chosen.** A benchmark program (in the crate, not in the merge gate) searches the settings for each
  level over a fixed corpus and records, per level, total output size and throughput, ours and the reference git's.
- **The corpus.** Deterministic and committed or generated: source code (the black crates' and gowonow's own, never
  git's), prose, structured text (JSON, CSV), executables, already-compressed files (PNG), all zeros, random bytes, and
  a large blob of several megabytes. The reference's sizes come from writing each file as a loose object with
  `-c core.looseCompression=N hash-object -w`; from M3, also from `pack-objects` with `-c pack.compression=N`.
- **Targets** (set by the user):
  1. Size: at each level, total output within 3 % of the reference's at the same level for levels 4 to 9, and within
     5 % for levels 1 to 3. Level 0 stores.
  2. Speed: at each level, throughput no worse than the reference's at the same level, measured like for like
     (both writing loose objects). A level that misses it is a failing target to fix, never a reason to copy
     settings.
  3. A ladder: sizes do not grow and times do not fall from level 1 to 9, within 1 % noise.
  4. The default level (−1) is the level the benchmark finds best (the knee of the size-against-time curve), whatever
     the reference's default is.
- **Record:** the benchmark's chosen settings and its results table go into the crate's documentation, with the date
  and machine, as provenance.
- **Tests:** round trip at every level on the sample set (8.2); level 0's output is the input length plus 5 bytes per
  stored block (plus the zlib or gzip wrapper); levels 1 to 9 compress 2,000,000 spaces to under 100,000 bytes; level
  9 is no bigger than level 1 on text and on an image-like sample; a size gate that fails only if any level is more
  than 10 % bigger than the reference on the samples (as today's gate does), with the table printed on request.

#### Correction 2: Huffman decoding from RFC 1951 §3.2.2, of our own design

Today's decoding tables and slow-path decoder follow zlib's inflate and a well-known small reference decoder. Rebuild
both from section 3.3.

- **Required behaviour.** Build canonical codes from code lengths (3.3); check completeness (3.3), refusing
  over-subscribed codes and incomplete ones except the allowed cases; decode every valid code of 1 to 15 bits; refuse a
  bit pattern that is no code; report "cut short" (not "corrupt") when the input ends inside a code.
- **A design of our own** (a suggestion; any design that meets the tests will do):
  - a single lookup table indexed by the next k input bits (k about 9 to 11, at most the longest code length), each
    entry holding a symbol and its code length, filled by putting each code of length L ≤ k, bit-reversed, in every
    entry whose low L bits equal it;
  - codes longer than k decoded by the left-justified comparison method (Moffat and Turpin, "On the implementation of
    minimum redundancy prefix codes", 1997): take the next 15 bits in code order (most significant first) as a number
    x; for each length L, the limit is (first code of length L plus the count of length L) shifted left by 15 − L; the
    code's length is the smallest L whose limit is above x, and its symbol is found from x shifted right by 15 − L, the
    first code of length L, and the position of length L's symbols in the sorted symbol list;
  - both paths built from the same counts and first codes, so they cannot disagree.
- **Tests:**
  - the RFC example: lengths (3, 3, 3, 3, 3, 2, 4, 4) give exactly the codes of 3.3;
  - the fixed code: lengths 8 for 0 to 143, 9 for 144 to 255, 7 for 256 to 279, 8 for 280 to 287 give the RFC 1951
    §3.2.6 table (00110000 to 10111111; 110010000 to 111111111; 0000000 to 0010111; 11000000 to 11000111);
  - completeness: over-subscribed refused; complete accepted; incomplete refused except one code of length 1 and an
    empty distance code;
  - both paths agree: for codes with lengths up to 15 (Fibonacci-like frequencies give the deepest codes), every symbol
    decodes from its code, by the table and by the long path;
  - a stream with codes longer than k round-trips, and cut at every 97th byte gives an error, never a panic;
  - hand-made streams: a stored block holding `hello`; a fixed-code block with a distance before the start (refused);
    block type 3 (refused); the zlib stream of `hello` that zlib itself writes, `78 9c cb 48 cd c9 c9 07 00 06 2c 02
    15`, decodes to `hello`;
  - every loose object the reference writes at every level, and every `gzip -1` to `-9` file of the samples, decodes.

#### Correction 3: FLEVEL from RFC 1950's meanings

- **Required behaviour:** the header of B13. The FLEVEL mapping is ours, from the RFC's four meanings; it is not
  expected to equal any other compressor's.
- **Loosen the tests** that pin zlib's exact header bytes (the unit test that lists zlib's second byte for each level,
  and the cross-check that compares our first two bytes with the reference's). Replace them with property tests: for
  every level, the first byte is 0x78, CMF × 256 + FLG is a multiple of 31, FDICT is clear, and FLEVEL is the mapping's
  value.
- **Tests:** the property tests above; the reference git reads (`cat-file`, `fsck`) loose objects we write at every
  level; we read streams with every FLEVEL and every CINFO from 0 to 7, and refuse CINFO 8 to 15.

#### Correction 4: rename the matcher's zlib-named settings

The three matcher settings and their documentation use zlib's names for them. Rename them for what they do (search
depth, defer limit, stop length, or names of the implementers' own), and name anything that carries a header field
after the RFC's field (FLEVEL, XFL). No identifier in the crate should be one of zlib's.

- **Tests:** none beyond the existing ones passing unchanged; the milestone audit checks the names.

#### Correction 5: the Adler-32 block limit from its arithmetic

Adler-32 keeps two sums modulo 65,521 (the largest prime below 2^16). Reducing them after every byte is slow, so the
sums run unreduced over a block of bytes, then are reduced. The block length must be derived in the code from this
arithmetic, not written as a bare number:

- at the start of a block both sums are at most 65,520; after n bytes of at most 255 each, the first sum is at most
  65,520 + 255n and the second at most (n + 1) × 65,520 + 255 × n(n + 1)/2;
- the block length is the largest n for which that bound fits the accumulator. For 32-bit unsigned sums it is 5,552:
  the bound is 4,294,690,200 at n = 5,552 and 4,296,171,735 at n = 5,553, past 2^32 − 1 = 4,294,967,295;
- with 64-bit sums the same inequality gives a far larger block; either is fine, as long as the code computes it.

- **Tests:** Adler-32 of nothing is 1; of `Wikipedia` is 0x11E60398; the bound holds at the derived n and fails at
  n + 1; runs of 0xFF of lengths n − 1, n, n + 1, 3n + 7 and 100,000 agree with a byte-at-a-time reference reduced
  after every byte; Adler-32 continued over two pieces equals Adler-32 of the whole. The same piecewise test for
  CRC-32, whose check value for `123456789` is 0xCBF43926.

#### Correction 6: reword docs and README

The crate's README and documentation say the levels search "the way zlib's levels of the same number do", come out
"within a few percent of zlib's size", and that tables or headers are set "as zlib sets it" or "as zlib's inflate keeps
one". Reword them to say what is true of the new code: the 0 to 9 scale is the one git's config uses; the settings
were chosen by our benchmark (correction 1), with its results; the header and gzip fields follow RFC 1950's and RFC
1952's meanings. Naming zlib as the format (RFC 1950), or as the other side of an interoperability test, is fine.

- **Tests:** none; the audit reads the text.

#### Also needed for S001, in M3: incremental compression and decompression

black-zlib works on whole buffers only; S001 needs B6. Add an incremental decompressor and compressor for zlib
streams, built on the same block code. Scheduled for M3 (packs from the network need it there and in M7); M1 does
without it.

- **Tests:** for a set of streams, feeding the input in pieces of every size from 1 to 17 bytes, and in random sizes,
  gives the same output, the same consumed count and the same error as whole; a stream followed by more bytes reports
  its end inside the piece that holds it; cut at every byte, it reports "needs more input" until the input ends, then
  E01005; the maximum (B5) holds across pieces.

### 8.2 Black-box tests to keep

From the legacy project's codec tests (which required byte-identical loose objects at every level; that requirement is
dropped):

- **The sample set**, which reaches every path of a deflate encoder: empty; one byte; `hello hello hello hello` and a
  newline; 100,000 zero bytes; 5,000 and 140,000 random bytes (more than a window, and more than a block of symbols);
  9,000 short patterned lines of text; that text, then 70,000 random bytes, then its first 5,000 bytes again (matches
  across a random gap); 3,000 random bytes followed by 40,000 bytes of a three-letter alphabet with a rare fourth byte.
- **For each sample and each level 0 to 9:** the reference reads our loose object (`cat-file -p` gives the sample,
  `fsck` passes); we read the reference's loose object written with `-c core.looseCompression=N`.

From black-zlib's own tests, kept:

- round trips at every level for raw deflate, zlib and gzip; prefix decompression (wanting 0, 1, 20 and 70,000 bytes,
  and from a stream cut in half); damaged streams refused (cut-off checksum, cut-off data, wrong checksum, bad header
  check, unknown method, preset dictionary, empty input); the maximum honoured (a megabyte of zeros with a limit of
  1,000, random data one byte over); two streams back to back, each with its count; level 0 stores; higher levels no
  bigger; long codes; length-limited codes complete by the Kraft sum; code-length run coding round-trips;
- the gzip cross-checks with the system's `gzip`, both ways, including two members joined;
- the reference-git cross-checks: we read the reference's objects at every level, the reference reads and checks ours,
  and the size gate (correction 1). The header-equality cross-check is replaced (correction 3).

### 8.3 Differential tests in gowonow (both object formats)

- The reference scripts in scope for `hash-object`, `cat-file`, large files, and pack-objects compression (the 2,000,000
  space blob at each combination of `core.compression` and `pack.compression`, by size class).
- Level config: every value from −2 to 10 and `x` for `core.compression`, `core.looseCompression` and
  `pack.compression`, and both orders of the first two: same exit code, and for valid values a loose object the
  reference reads.
- Damaged loose objects (2.2): cut short, checksum changed, not zlib, empty, bytes appended: same exit codes and the
  same outcome (refused or not) for `cat-file -p`, `cat-file -t` and `fsck`.
- From M3: packs written at each `pack.compression` are read and verified by the reference (`index-pack`, `verify-pack`),
  compared by content.

### 8.4 Fuzzer seeds

- Random bytes as a zlib stream and as gzip: never a panic, never output past the maximum.
- Valid streams with random bit flips and truncations: an error or the right output, never a panic.
- Random data compressed at random levels, fed back in random pieces: round trip.

## 9. Deliberately left out

- **Byte equality with zlib's output.** Not required by the plan; deflate output is ours.
- **Preset dictionaries.** git never writes them; refused (E01008).
- **Writing gzip optional header fields** (name, comment, extra, header CRC): read, never written.
- **Window sizes below 32 KiB when compressing.** We always write CINFO 7.
- **zlib's flush modes** beyond what B6 needs (sync and full flushes): nothing in scope uses them.
- **Raw deflate for zip archives** is RFC 1951 without a wrapper and is already in black-zlib; it is the archive spec's
  concern (M9).

## 10. Open questions

None. Closed:

1. **Size and speed margins** (user): 3 % at levels 4 to 9, 5 % at 1 to 3, speed no worse (correction 1).
2. **Incremental codec** (lead): M3 (B6).
3. **The gzip OS byte** (user): 255 on every platform (3.4).
4. **The default level** (user): whatever the benchmark finds best, even if it differs from the reference's (B14).
5. **Error codes:** settled in the register, `specs/errors.md`. E01009 stays here, with the level's value type.

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. Reserved for this spec's future codes: E01330 to E01359.

| Code | Summary |
|---|---|
| E01004 | Compressed data is corrupt |
| E01005 | Compressed data is cut short |
| E01006 | Checksum mismatch (Adler-32 or CRC-32) |
| E01007 | Decompressed output over the stated maximum |
| E01008 | Unsupported zlib stream (preset dictionary, method, window) |
| E01009 | Compression level out of range |
