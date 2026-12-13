# Spec: object hashing

No code, no pseudocode, no identifiers from git's source.

Sources: FIPS 180-4 (SHA-1 and SHA-256); Marc Stevens, "Counter-cryptanalysis", CRYPTO 2013; Marc Stevens and Dan
Shumow, "Speeding up detection of SHA-1 collision attacks using unavoidable attack conditions", USENIX Security 2017;
black-box runs of the reference git 2.47.3.

## 1. Purpose and boundary

This module names objects and checks file checksums. It covers:

- the two hash functions, SHA-1 and SHA-256, behind seam S002 (Object hash);
- the binary and hexadecimal forms of a hash, and the names of the two object formats;
- SHA-1 collision detection: refusing input that is half of a known SHA-1 collision attack. This is a clean rewrite
  inside the black-hash sibling crate (`/home/sy/github/rust/black-hash`), replacing its `src/sha1dc/` directory.

It stops at:

- what bytes are hashed for an object (the type, size and content framing): the objects spec;
- abbreviated hex names, revision syntax and `^{}` peeling: the refs and revision-syntax specs;
- choosing the object format of a repository (discovery, `extensions.objectFormat`): the discovery and config specs,
  which use the names defined here;
- SHA-256 to SHA-1 translation: S035, milestone M7.

**For the implementers of collision detection:** delete black-hash's `src/sha1dc/` directory without opening it. Its
files are a mechanical port of the original C library, and the clean rewrite must come from this spec and the two
papers only. The rest of black-hash (plain SHA-1, SHA-256, block buffering) is the user's own clean code and may be
read and reused.

## 2. Observable interface

### 2.1 Object format names

| Name | Hash | Binary length | Hex length |
|---|---|---|---|
| `sha1` | SHA-1 | 20 bytes | 40 digits |
| `sha256` | SHA-256 | 32 bytes | 64 digits |

The names are matched exactly and are case-sensitive: `SHA256` is not a format name. They appear in:

- `init --object-format=<name>` and `clone --object-format=<name>`;
- the environment variable `GIT_DEFAULT_HASH`, read by `init` when no option is given;
- the config key `extensions.objectFormat`;
- `rev-parse --show-object-format`, which prints the name followed by a newline.

```text
$ git init -q --object-format=sha512 q
fatal: unknown hash algorithm 'sha512'
$ echo $?
128
$ GIT_DEFAULT_HASH=SHA256 git init -q q3
fatal: unknown hash algorithm 'SHA256'
```

We report an unknown name with E01003 (section 6), exit 128.

### 2.2 Hex forms

- A full object name in hex is exactly 40 (SHA-1) or 64 (SHA-256) hexadecimal digits.
- **Output** is always lower case.
- **Input** accepts upper and lower case, and mixed case, wherever a full hex name is read from the user. The
  reference resolves `E69DE29BB2D1D6434B8B29AE775AD8C2E48C5391` to the lower-case name.
- The null name is all zeros: 40 or 64 `0` digits. It means "no object" in formats that use it (reflogs, ref updates,
  the hooks' arguments); it is never the name of a real object.
- Formats that store a name in binary (trees, the index, packs and their indexes, the commit-graph) store the raw 20 or
  32 bytes, most significant byte first, which is the digest's own byte order.

```text
$ git rev-parse --verify E69DE29BB2D1D6434B8B29AE775AD8C2E48C5391
e69de29bb2d1d6434b8b29ae775ad8c2e48c5391
$ git rev-parse --verify 0000000000000000000000000000000000000000
0000000000000000000000000000000000000000
```

### 2.3 The collision error

When SHA-1 input is half of a collision attack, the reference stops with exit 128 and prints the ordinary SHA-1 of
the whole input. We do the same with our own wording (E01001, section 6).

## 3. Formats

### 3.1 SHA-1 and SHA-256

Both are exactly as FIPS 180-4 defines them: 64-byte blocks, the standard padding (a single 1 bit, zero bits, and the
message length in bits as a 64-bit big-endian number), big-endian words, and the standard initial values and round
constants. The digest is the final chaining value written big-endian: 5 words (20 bytes) for SHA-1, 8 words (32 bytes)
for SHA-256.

Test vectors (FIPS 180-4's examples, and the one-million-`a` message):

```text
""                                                         sha1   da39a3ee5e6b4b0d3255bfef95601890afd80709
""                                                         sha256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
"abc"                                                      sha1   a9993e364706816aba3e25717850c26c9cd0d89d
"abc"                                                      sha256 ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"   sha1   84983e441c3bd26ebaae4aa1f95129e5e54670f1
"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"   sha256 248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1
1,000,000 x "a"                                            sha1   34aa973cd4c4daa4f61eeb2bdbad27316534016f
1,000,000 x "a"                                            sha256 cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0
```

Object names from the reference (the framing is the objects spec's; these check the two formats end to end):

```text
$ printf '' | git hash-object --stdin                      # SHA-1 repository
e69de29bb2d1d6434b8b29ae775ad8c2e48c5391
$ printf 'hello\n' | git hash-object --stdin
ce013625030ba8dba906f756967f9e9ca394464a
$ git mktree </dev/null
4b825dc642cb6eb9a060e54bf8d69288fbee4904
$ printf '' | git hash-object --stdin                      # SHA-256 repository
473a0f4c3be8a93681a267e3b1e9a7dcda1185436fe141f7749120a303721813
$ printf 'hello\n' | git hash-object --stdin
2cf8d83d9ee29543b34a87727421fdecb7e3f3a183d337639025de576db9ebb4
$ git mktree </dev/null
6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321
```

### 3.2 SHA-1's steps, in the notation collision detection needs

FIPS 180-4's SHA-1 compression, restated so the detection rules below can refer to it. All arithmetic is on 32-bit
words, addition modulo 2^32; ROTL^n and ROTR^n rotate left and right by n bits.

- **Message expansion.** The block gives 16 big-endian words W_0 … W_15. For t from 16 to 79,
  W_t = ROTL^1(W_{t-3} XOR W_{t-8} XOR W_{t-14} XOR W_{t-16}).
- **State.** Five words (a, b, c, d, e). "The state before step t" is the five words as they stand before step t is
  applied; the state before step 0 is the input chaining value H_in.
- **Step t** (t from 0 to 79), with f_t and K_t as in FIPS 180-4 (choose for t below 20, parity for 20 to 39,
  majority for 40 to 59, parity for 60 to 79):
  T = ROTL^5(a) + f_t(b, c, d) + e + K_t + W_t; then the new state is (T, a, ROTL^30(b), c, d).
- **Step t backwards.** Each step can be undone given W_t. From the state after step t, (a', b', c', d', e'), the
  state before it is a = b', b = ROTR^30(c'), c = d', d = e', and
  e = a' − ROTL^5(a) − f_t(b, c, d) − K_t − W_t, using the a, b, c, d just recovered.
- **Output.** H_out = H_in + (the state after step 79), word by word.

### 3.3 Disturbance vectors

A disturbance vector (DV) is a sequence of 32-bit words DV_t over the integers that satisfies SHA-1's expansion
relation for every t:

- DV_t = ROTL^1(DV_{t-3} XOR DV_{t-8} XOR DV_{t-14} XOR DV_{t-16}).

Any 16 consecutive words fix the whole sequence: forwards by that relation, backwards by
DV_{t-16} = ROTR^1(DV_t) XOR DV_{t-3} XOR DV_{t-8} XOR DV_{t-14}. Detection needs DV_t for t from −5 to 79.

The papers name DVs in two families, with parameters K (a step) and b (a bit), each defined by its 16 words from
DV_K to DV_{K+15}:

- **Type I(K, b):** DV_K to DV_{K+14} are zero, and DV_{K+15} = 2^b.
- **Type II(K, b):** DV_{K+1} = DV_{K+3} = 2^((b+31) mod 32), DV_{K+15} = 2^b, and the other words in the window are
  zero.

**The message difference.** A DV says where the attack places a disturbance; each disturbance needs corrections in the
next five steps (a local collision). The XOR difference between the two colliding blocks' expanded messages is then,
for t from 0 to 79:

- δW_t = DV_t XOR ROTL^5(DV_{t-1}) XOR DV_{t-2} XOR ROTL^30(DV_{t-3}) XOR ROTL^30(DV_{t-4}) XOR ROTL^30(DV_{t-5}).

Because the expansion is linear and commutes with rotation, δW_t also satisfies the expansion relation, so
W_t XOR δW_t is the expansion of a real 64-byte block.

**The set.** Detection checks these 32 DVs, the set the 2017 paper uses. Each has a test step, i: the papers pick a
step where the DV's state difference is zero, which needs DV_{i-5} to DV_{i-1} all zero. Only two test steps are
used, 58 and 65, so hashing saves only two intermediate states per block.

| Family | DVs | Test step |
|---|---|---|
| I | I(43,0), I(44,0), I(45,0), I(46,0), I(46,2), I(47,0), I(47,2), I(48,0), I(48,2), I(49,0), I(49,2) | 58 |
| I | I(50,0), I(50,2), I(51,0), I(51,2), I(52,0) | 65 |
| II | II(45,0), II(46,0), II(46,2), II(47,0), II(48,0), II(49,0), II(49,2) | 58 |
| II | II(50,0), II(50,2), II(51,0), II(51,2), II(52,0), II(53,0), II(54,0), II(55,0), II(56,0) | 65 |

The type I DVs with K of 50 or more would also be valid at step 58; 65 is the published choice and is kept so the two
saved states serve every DV. The order of the DVs is ours to choose; nothing observable depends on it.

Spot values, for checking a derivation (hex words):

```text
DV        δW_0      δW_15     δW_79     DV_79     nonzero δW words of 80
I(43,0)   08000000  08000018  80000599  00000080  68
I(52,0)   04000010  60000000  80000012  00000010  68
II(45,0)  ec000014  b0000004  00000967  00000028  69
II(52,0)  0c000002  b8000010  00000014  00000012  69
II(56,0)  2600001a  2c000004  c0000046  00000002  69
```

### 3.4 The unavoidable bit conditions

Notation: `W<j>[<p>]` is bit p of the expanded message word W_j, bit 0 being the least significant. A relation
`W<j>[<p>]^W<k>[<q>]=<c>` holds for a block when those two bits XOR to c. A block passes the pre-filter for a DV when
it satisfies every relation listed for that DV (B12).

**How the table was derived** (the method of the 2017 paper, carried out by the spec team; the implementers use the
table, and may re-derive it as a check):

1. **The window.** Between step 35 and step 64 an attack along a DV follows the DV's local collisions exactly: every
   state difference is the single bit the DV puts there, with no carries. Steps before 35 may be the attack's own
   non-linear path; steps after 64 carry no relations in the paper's set either.
2. **One local collision.** A local collision started at step t in bit b (DV_t has bit b set) flips bit b of the new
   word a in one direction; call its sign σ (+ when the bit goes from 0 to 1). It brings these signed terms into the
   step equations, bit positions taken modulo 32: at step t, the message difference in bit b, which must produce the
   flip; at t+1, σ in bit b+5 from the rotated a word; at t+2, a change of f's first input in bit b; at t+3 and t+4, a
   change of f's second and third inputs in bit b+30; at t+5, σ in bit b+30 from the e word.
3. **The round function.** When one input bit of f flips: the parity function (steps 20 to 39 and 60 to 79) always
   flips its output, with a sign that depends on other state bits (free); the majority function (steps 40 to 59)
   flips its output or not, and when it does, the sign is σ. When two or more inputs flip in the same bit of the same
   step, f's output there may be anything (no change, +, −).
4. **One step's equation.** For each step s from 35 to 64: the sum of every signed term entering s (rotated a, f, e,
   and the message word in each bit set in δW_s) must equal the sum of σ·2^b over the local collisions that start at
   s, modulo 2^32. A message bit's signed difference is +2^p when that bit of W_s is 0 and −2^p when it is 1. The
   unknowns are the signs σ of the local collisions started at steps 30 to 64, the f choices, and the message bits at
   the set bits of δW_s.
5. **Solving.** Enumerate each step's solutions and keep their affine hull over GF(2) in the unknowns σ and message
   bits (the f choices are forgotten). Intersect the hulls of all steps, eliminate every σ, and keep the relations that
   are left on message bits alone. Bit 31 never yields a relation (+2^31 and −2^31 are equal modulo 2^32).
6. **Why the result is safe.** Taking hulls, and treating each f choice as independent, can only lose relations,
   never invent them: every relation found holds for every attack that fits the window's model.

**Checks made on the table:**

- The two blocks of each fixture's collision (bytes 192 and 256 of the SHAttered prefixes, 512 and 576 of the
  SHA-mbles files) pass the filter for II(52,0), the DV that detects them; so the pre-filter never hides them.
- On 20,000 random blocks about 0.05 DVs per block survive the filter (one block in twenty costs one recompression),
  against 32 DVs per block without it.
- Against the reference's own pre-filter (the original library's table, read only to check ours): it uses 373
  relations. Ours imply 372 of them and they imply all of ours but one. That one, `W35[30]^W36[3]=1` for I(52,0),
  is left out of the table as a precaution (fewer relations is always safe). The reference's extra relation, bit 1
  of W37 XOR bit 6 of W37 = 0 for I(51,2), does not follow from the method and is not used.

The table: 372 relations, by DV.

```text
I(43,0)   W37[4]^W47[29]=1 W39[4]^W47[29]=0 W40[29]^W47[29]=1 W41[4]^W47[29]=1 W42[29]^W47[29]=0 W43[4]^W47[29]=0
          W44[29]^W47[29]=1 W46[29]^W47[29]=0 W58[0]^W63[30]=1 W59[5]^W63[30]=0 W61[1]^W62[6]=1
I(44,0)   W38[4]^W48[29]=1 W40[4]^W48[29]=0 W40[29]^W48[29]=1 W41[29]^W48[29]=1 W42[4]^W48[29]=1 W43[29]^W48[29]=0
          W44[4]^W48[29]=0 W45[29]^W48[29]=1 W47[29]^W48[29]=0 W59[0]^W64[30]=1 W60[5]^W64[30]=0 W62[1]^W63[6]=1
I(45,0)   W35[4]^W39[29]=0 W39[4]^W49[29]=1 W41[4]^W49[29]=0 W41[29]^W49[29]=1 W42[29]^W49[29]=1 W43[4]^W49[29]=1
          W44[29]^W49[29]=0 W45[4]^W49[29]=0 W46[29]^W49[29]=1 W48[29]^W49[29]=0 W60[0]^W61[5]=1 W63[1]^W64[6]=1
I(46,0)   W36[4]^W40[29]=0 W40[4]^W50[29]=1 W42[4]^W50[29]=0 W42[29]^W50[29]=1 W43[29]^W50[29]=1 W44[4]^W50[29]=1
          W45[29]^W50[29]=0 W46[4]^W50[29]=0 W47[29]^W50[29]=1 W49[29]^W50[29]=0 W61[0]^W62[5]=1
I(46,2)   W35[1]^W36[6]=1 W39[1]^W47[1]=1 W40[6]^W47[1]=0 W42[6]^W47[1]=0 W44[6]^W47[1]=0 W46[6]^W47[1]=0
          W61[2]^W62[7]=1
I(47,0)   W37[4]^W41[29]=0 W40[29]^W41[29]=0 W41[4]^W51[29]=1 W43[4]^W51[29]=0 W43[29]^W51[29]=1 W44[29]^W51[29]=1
          W45[4]^W51[29]=1 W46[29]^W51[29]=0 W47[4]^W51[29]=0 W48[29]^W51[29]=1 W50[29]^W51[29]=0 W62[0]^W63[5]=1
I(47,2)   W36[1]^W37[6]=1 W40[1]^W48[1]=1 W41[6]^W48[1]=0 W43[6]^W48[1]=0 W45[6]^W48[1]=0 W47[6]^W48[1]=0
          W62[2]^W63[7]=1
I(48,0)   W35[4]^W39[29]=0 W38[4]^W42[29]=0 W40[29]^W42[29]=0 W41[29]^W42[29]=0 W42[4]^W52[29]=1 W44[4]^W52[29]=0
          W44[29]^W52[29]=1 W45[29]^W52[29]=1 W46[4]^W52[29]=1 W47[29]^W52[29]=0 W48[4]^W52[29]=0 W49[29]^W52[29]=1
          W51[29]^W52[29]=0 W63[0]^W64[5]=1
I(48,2)   W37[1]^W38[6]=1 W41[1]^W49[1]=1 W42[6]^W49[1]=0 W44[6]^W49[1]=0 W46[6]^W49[1]=0 W48[6]^W49[1]=0
          W63[2]^W64[7]=1
I(49,0)   W36[4]^W40[29]=0 W39[4]^W43[29]=0 W41[29]^W43[29]=0 W42[29]^W43[29]=0 W43[4]^W53[29]=1 W45[4]^W53[29]=0
          W45[29]^W53[29]=1 W46[29]^W53[29]=1 W47[4]^W53[29]=1 W48[29]^W53[29]=0 W49[4]^W53[29]=0 W50[29]^W53[29]=1
          W52[29]^W53[29]=0
I(49,2)   W35[1]^W36[6]=1 W38[1]^W40[1]=1 W39[6]^W40[1]=0 W42[1]^W50[1]=1 W43[6]^W50[1]=0 W45[6]^W50[1]=0
          W47[6]^W50[1]=0 W49[6]^W50[1]=0
I(50,0)   W36[4]^W41[29]=1 W37[4]^W41[29]=0 W40[4]^W44[29]=0 W42[29]^W44[29]=0 W43[29]^W44[29]=0 W44[4]^W54[29]=1
          W46[4]^W54[29]=0 W46[29]^W54[29]=1 W47[29]^W54[29]=1 W48[4]^W54[29]=1 W49[29]^W54[29]=0 W50[4]^W54[29]=0
          W51[29]^W54[29]=1 W53[29]^W54[29]=0
I(50,2)   W36[1]^W37[6]=1 W39[1]^W41[1]=1 W40[6]^W41[1]=0 W43[1]^W51[1]=1 W44[6]^W51[1]=0 W46[6]^W51[1]=0
          W48[6]^W51[1]=0 W50[6]^W51[1]=0
I(51,0)   W35[3]^W39[28]=0 W37[4]^W42[29]=1 W38[4]^W42[29]=0 W41[4]^W45[29]=0 W43[29]^W45[29]=0 W44[29]^W45[29]=0
          W45[4]^W55[29]=1 W47[4]^W55[29]=0 W47[29]^W55[29]=1 W48[29]^W55[29]=1 W49[4]^W55[29]=1 W50[29]^W55[29]=0
          W51[4]^W55[29]=0 W52[29]^W55[29]=1 W54[29]^W55[29]=0
I(51,2)   W35[5]^W39[30]=0 W37[1]^W38[6]=1 W40[1]^W42[1]=1 W41[6]^W42[1]=0 W44[1]^W52[1]=1 W45[6]^W52[1]=0
          W47[6]^W52[1]=0 W49[6]^W52[1]=0 W51[6]^W52[1]=0
I(52,0)   W38[4]^W43[29]=1 W39[4]^W43[29]=0 W42[4]^W46[29]=0 W44[29]^W46[29]=0 W45[29]^W46[29]=0 W46[4]^W56[29]=1
          W48[4]^W56[29]=0 W48[29]^W56[29]=1 W49[29]^W56[29]=1 W50[4]^W56[29]=1 W51[29]^W56[29]=0 W52[4]^W56[29]=0
          W53[29]^W56[29]=1 W55[29]^W56[29]=0
II(45,0)  W36[4]^W40[29]=0 W41[4]^W45[29]=0 W43[29]^W45[29]=0 W44[29]^W45[29]=0 W47[4]^W53[29]=1 W49[4]^W53[29]=0
          W49[29]^W53[29]=1 W50[29]^W53[29]=1 W52[29]^W53[29]=0 W60[0]^W61[5]=1 W63[1]^W64[6]=1
II(46,0)  W37[4]^W41[29]=0 W40[29]^W41[29]=0 W42[4]^W46[29]=0 W44[29]^W46[29]=0 W45[29]^W46[29]=0 W48[4]^W54[29]=1
          W50[4]^W54[29]=0 W50[29]^W54[29]=1 W51[29]^W54[29]=1 W53[29]^W54[29]=0 W61[0]^W62[5]=1
II(46,2)  W36[1]^W37[6]=1 W41[1]^W43[1]=1 W42[6]^W43[1]=0 W47[1]^W51[1]=1 W48[6]^W51[1]=0 W50[6]^W51[1]=0
          W61[2]^W62[7]=1
II(47,0)  W35[3]^W39[28]=0 W35[4]^W39[29]=0 W38[4]^W42[29]=0 W40[29]^W42[29]=0 W41[29]^W42[29]=0 W43[4]^W47[29]=0
          W45[29]^W47[29]=0 W46[29]^W47[29]=0 W49[4]^W55[29]=1 W51[4]^W55[29]=0 W51[29]^W55[29]=1 W52[29]^W55[29]=1
          W54[29]^W55[29]=0 W62[0]^W63[5]=1
II(48,0)  W35[30]^W40[28]=1 W36[3]^W40[28]=0 W36[4]^W40[29]=0 W39[4]^W43[29]=0 W41[29]^W43[29]=0 W42[29]^W43[29]=0
          W44[4]^W48[29]=0 W46[29]^W48[29]=0 W47[29]^W48[29]=0 W50[4]^W56[29]=1 W52[4]^W56[29]=0 W52[29]^W56[29]=1
          W53[29]^W56[29]=1 W55[29]^W56[29]=0 W63[0]^W64[5]=1
II(49,0)  W36[30]^W41[28]=1 W37[3]^W41[28]=0 W37[4]^W41[29]=0 W40[4]^W44[29]=0 W42[29]^W44[29]=0 W43[29]^W44[29]=0
          W45[4]^W49[29]=0 W47[29]^W49[29]=0 W48[29]^W49[29]=0 W51[4]^W57[29]=1 W53[4]^W57[29]=0 W53[29]^W57[29]=1
          W54[29]^W57[29]=1 W56[29]^W57[29]=0
II(49,2)  W36[0]^W41[30]=1 W37[5]^W41[30]=0 W39[1]^W41[1]=1 W40[6]^W41[1]=0 W44[1]^W46[1]=1 W45[6]^W46[1]=0
          W50[1]^W54[1]=1 W51[6]^W54[1]=0 W53[6]^W54[1]=0
II(50,0)  W37[30]^W42[28]=1 W38[3]^W42[28]=0 W38[4]^W42[29]=0 W41[4]^W45[29]=0 W43[29]^W45[29]=0 W44[29]^W45[29]=0
          W46[4]^W50[29]=0 W48[29]^W50[29]=0 W49[29]^W50[29]=0 W52[4]^W58[29]=1 W54[4]^W58[29]=0 W54[29]^W58[29]=1
          W55[29]^W58[29]=1 W57[29]^W58[29]=0
II(50,2)  W37[0]^W42[30]=1 W38[5]^W42[30]=0 W40[1]^W42[1]=1 W41[6]^W42[1]=0 W45[1]^W47[1]=1 W46[6]^W47[1]=0
          W51[1]^W55[1]=1 W52[6]^W55[1]=0 W54[6]^W55[1]=0
II(51,0)  W38[30]^W43[28]=1 W39[3]^W43[28]=0 W39[4]^W43[29]=0 W42[4]^W46[29]=0 W44[29]^W46[29]=0 W45[29]^W46[29]=0
          W47[4]^W51[29]=0 W49[29]^W51[29]=0 W50[29]^W51[29]=0 W53[4]^W59[29]=1 W55[4]^W59[29]=0 W55[29]^W59[29]=1
          W56[29]^W59[29]=1 W58[29]^W59[29]=0
II(51,2)  W38[0]^W43[30]=1 W39[5]^W43[30]=0 W41[1]^W43[1]=1 W42[6]^W43[1]=0 W46[1]^W48[1]=1 W47[6]^W48[1]=0
          W52[1]^W56[1]=1 W53[6]^W56[1]=0 W55[6]^W56[1]=0
II(52,0)  W36[4]^W38[4]=1 W39[30]^W44[28]=1 W40[3]^W44[28]=0 W40[4]^W44[29]=0 W43[4]^W47[29]=0 W45[29]^W47[29]=0
          W46[29]^W47[29]=0 W48[4]^W52[29]=0 W50[29]^W52[29]=0 W51[29]^W52[29]=0 W54[4]^W60[29]=1 W56[4]^W60[29]=0
          W56[29]^W60[29]=1 W57[29]^W60[29]=1 W59[29]^W60[29]=0
II(53,0)  W37[4]^W40[29]=0 W39[4]^W40[29]=1 W41[3]^W45[28]=0 W41[4]^W45[29]=0 W44[4]^W48[29]=0 W46[29]^W48[29]=0
          W47[29]^W48[29]=0 W49[4]^W53[29]=0 W51[29]^W53[29]=0 W52[29]^W53[29]=0 W55[4]^W61[29]=1 W57[4]^W61[29]=0
          W57[29]^W61[29]=1 W58[29]^W61[29]=1
II(54,0)  W36[4]^W41[29]=1 W38[4]^W41[29]=0 W40[4]^W41[29]=1 W42[3]^W46[28]=0 W42[4]^W46[29]=0 W45[4]^W49[29]=0
          W47[29]^W49[29]=0 W48[29]^W49[29]=0 W50[4]^W54[29]=0 W52[29]^W54[29]=0 W53[29]^W54[29]=0 W56[4]^W59[29]=0
          W58[4]^W62[29]=0 W58[29]^W59[29]=0
II(55,0)  W37[4]^W42[29]=1 W39[4]^W42[29]=0 W40[29]^W42[29]=1 W41[4]^W42[29]=1 W43[3]^W47[28]=0 W43[4]^W47[29]=0
          W46[4]^W50[29]=0 W48[29]^W50[29]=0 W49[29]^W50[29]=0 W51[4]^W55[29]=0 W53[29]^W55[29]=0 W54[29]^W55[29]=0
          W57[4]^W59[29]=0 W59[4]^W63[29]=0
II(56,0)  W38[4]^W43[29]=1 W40[4]^W43[29]=0 W40[29]^W43[29]=1 W41[29]^W43[29]=1 W42[4]^W43[29]=1 W44[3]^W48[28]=0
          W44[4]^W48[29]=0 W47[4]^W51[29]=0 W49[29]^W51[29]=0 W50[29]^W51[29]=0 W52[4]^W56[29]=0 W54[29]^W56[29]=0
          W55[29]^W56[29]=0 W60[4]^W64[29]=0
```

## 4. Behaviour rules

### Hashing (S002)

- **B1.** Given any bytes, when hashed with SHA-1 or SHA-256, then the digest equals FIPS 180-4's for those bytes,
  except that SHA-1 input that is half of a detected attack is refused (B8). The digest is 20 or 32 bytes.
- **B2.** Given bytes fed in pieces of any sizes, when the hash is finished, then the result (digest or refusal) is the
  same as hashing them in one piece.
- **B3.** Given the hex form of a digest, when printed, then it is lower case, two digits per byte, in byte order.
- **B4.** Given a full hex name on input, when parsed, then upper and lower case digits are both accepted; any other
  character, or a length other than the format's, is refused with E01002 where a full name is required. (Where an
  abbreviation is allowed, the revision-syntax spec decides.)
- **B5.** Given an object format name, when it is not exactly `sha1` or `sha256`, then it is refused with E01003.
- **B6.** In SHA-1 repositories every SHA-1 we compute uses collision detection: object names, and the trailing
  checksums of the index, packs, pack indexes (`.idx`) and the commit-graph. There is no plain-SHA-1 path for file
  checksums (decided by the user). For input that is not an attack the digest is the same as plain SHA-1's, so files
  stay byte-compatible; a checksum over attack input is refused like any other SHA-1 (E01001).

### SHA-1 collision detection

- **B7. Every block is checked.** Given SHA-1 input, when each 64-byte block is compressed, including the final
  padding blocks, then the hasher saves the state before step 58 and the state before step 65, finishes the block as
  usual to get H_out, and then tests the block against the DVs (B9) that the pre-filter (B11) leaves.
- **B8. What is detected.** Given a block that is the last near-collision block of an identical-prefix or
  chosen-prefix collision attack built on one of the 32 DVs, when it is tested, then the test finds that a different
  block, from a different input chaining value, gives the same H_out: the input is half of a colliding pair. SHAttered
  (2017, identical prefix) and SHA-mbles (2020, chosen prefix) are both of this kind. Both halves of a pair are
  detected, since each one's partner is the other.
- **B9. The test for one DV**, given the block's expanded message W_0 … W_79, its two saved states, and its H_out:
  1. Form the partner's expanded message W'_t = W_t XOR δW_t for t from 0 to 79, with δW from section 3.3.
  2. Take the saved state before the DV's test step i. An attack following the DV has no state difference there, so
     this is also the partner's state before step i.
  3. Run steps i−1 down to 0 backwards with W' (section 3.2). The result is the partner's input chaining value H'_in.
  4. Run steps i to 79 forwards with W' from the saved state, and add H'_in word by word: the partner's output H'_out.
  5. If H'_out equals H_out in all five words, the block is part of an attack along this DV.
- **B10. After a detection.** Given that a block was detected, when hashing continues, then the chaining value goes on
  exactly as plain SHA-1's would; the first detected block's position is remembered; finishing gives a refusal that
  carries the plain SHA-1 digest of all the input and the byte offset of the first detected block within the hashed
  bytes (padding included in the count, so the offset is a multiple of 64).
- **B11. The pre-filter (optional).** Given a block's expanded message, when a pre-filter is in use, then it returns
  the subset of the 32 DVs still worth testing, and only those are tested. A pre-filter may only drop a DV for a block
  that cannot be a near-collision block along that DV. The filter that keeps every DV is always correct. Results with
  any correct pre-filter are identical to results without one: the pre-filter is a speed choice and changes no output,
  and a test proves it (section 8). Section 7 describes the two options.
- **B12. The unavoidable bit conditions.** The 2017 paper's pre-filter rests on this: for each DV, every attack along
  it must satisfy certain relations between single bits of the expanded message, each of the form "bit p of W_j XOR
  bit q of W_k equals a constant", in the steps where the attack follows the DV's local collisions. They arise because
  the XOR difference δW is fixed, but the signed difference W' − W depends on the bit values of W (a difference in a
  bit that is 0 in W adds 2^p, one in a bit that is 1 subtracts it), and the corrections of a local collision only
  cancel the disturbance when their signs agree in a fixed way. A relation that holds on every path the attack can use
  is unavoidable. Each relation holds by chance for about half of all blocks, so a DV with r relations survives the
  filter for about one block in 2^r. A block passes the filter for a DV when it satisfies every relation listed for
  that DV in section 3.4; the relations were derived by the method of 3.4, and the table there is the contract.
- **B13. The hardened digest.** The 2013 paper also describes a protective mode that, on detection, gives a digest
  different from SHA-1's (the detected block is compressed further, so the pair no longer collide). The reference git
  turns that mode off and prints the plain digest, and we do the same. The mode is not part of the contract.

### Observed at the reference

The SHAttered and SHA-mbles fixtures in black-hash's `tests/data` (sizes 320, 320, 640 and 640 bytes):

```text
$ git hash-object shattered-1-prefix.bin
ef380704685cc8e54de9bc13556d1ff7026ec0cc
$ git hash-object shattered-2-prefix.bin
6e98aef8bba6ff517f5b164d7418c5e2a6cf90c9
$ git hash-object sha-mbles-1.bin
5a7c30e97646c66422abe0a9793a5fcb9f1cf8d6
$ git hash-object sha-mbles-2.bin
fe39178400a7ebeedca8ccfd0f3a64ceecdb9cda
```

All four succeed (exit 0), with different names. An object's hashed bytes start with its type and size, which moves
the attack blocks off the 64-byte boundaries and changes the chaining value before them, and an attack only works from
the chaining value it was built on. So these fixtures are not attacks as blobs, and `hash-object` is not the way to see
the refusal.

Hashed as raw bytes from offset 0 (with the reference's own test helper, which hashes standard input with the same
SHA-1 the reference uses for objects), every fixture is refused, exit 128:

```text
shattered-1-prefix.bin  fatal: SHA-1 appears to be part of a collision attack: f92d74e3874587aaf443d1db961d4e26dde13e9c
shattered-2-prefix.bin  fatal: SHA-1 appears to be part of a collision attack: f92d74e3874587aaf443d1db961d4e26dde13e9c
sha-mbles-1.bin         fatal: SHA-1 appears to be part of a collision attack: 8ac60ba76f1999a1ab70223f225aefdc78d4ddc0
sha-mbles-2.bin         fatal: SHA-1 appears to be part of a collision attack: 8ac60ba76f1999a1ab70223f225aefdc78d4ddc0
```

The digest printed is the plain SHA-1 of the input, the same as `sha1sum` gives (and the same for both halves of a
pair, which is the collision):

```text
$ sha1sum shattered-1-prefix.bin sha-mbles-1.bin
f92d74e3874587aaf443d1db961d4e26dde13e9c  shattered-1-prefix.bin
8ac60ba76f1999a1ab70223f225aefdc78d4ddc0  sha-mbles-1.bin
```

The full first SHAttered PDF is refused the same way, with `38762cf7f55934b34d179ae6a4c80cadccbb7f0a`. The first
detected block is the last block of each fixture: byte 256 in the SHAttered prefixes (blocks 3 and 4 are the two
near-collision blocks; the files differ only there) and byte 576 in the SHA-mbles files (all ten blocks differ).

## 5. Edge cases and hostile input

- **Empty input:** one padding block, checked like any other; the digest is the FIPS one above.
- **Input of every length modulo 64,** including 55, 56, 63 and 64 bytes, where the padding needs one or two blocks.
- **Very large input** (over 4 GiB): hashed in pieces; the bit length in the padding is a 64-bit count and must not
  wrap at 32 bits.
- **The attack after other data:** an attack block preceded by its genuine prefix and followed by any data is still
  detected (the fixture followed by 1,000 random bytes is refused at the same offset).
- **The attack after foreign data:** the fixture preceded by other bytes (such as an object's type and size) is not an
  attack and gets the plain digest.
- **One bit changed** in a detected block: no longer an attack; plain digest, no refusal.
- **Hostile non-attack input:** detection costs the same for every block whatever its content; no input makes it slower
  than testing all 32 DVs per block.
- **False positives:** for input not built along a DV, the chance that a random block passes B9 is negligible (it needs
  a 160-bit equality to hold by chance); the papers treat it as never happening.
- **Hex input:** 39 or 41 digits, a non-hex character, a leading `+` or space, or a SHA-256-length name in a SHA-1
  repository: E01002 where a full name is required.

## 6. Messages and exit codes

| Code | When | Message (our wording) | Exit |
|---|---|---|---|
| E01001 | SHA-1 input is half of a collision attack | `error[E01001]: refusing data built as half of a SHA-1 collision attack (the block at byte <offset> completes one); its SHA-1 is <hex>` | 128 |
| E01002 | Not a full hex object name where one is required | `error[E01002]: '<text>' is not a full object name: expected <40 or 64> hexadecimal digits for <sha1 or sha256>` | 128 |
| E01003 | Unknown object format name | `error[E01003]: unknown object format '<name>': the formats are sha1 and sha256` | 128 |

- E01001's message keeps the word "collision" and the plain digest in hex, since tests of the reference look for both.
- `<offset>` counts from the first byte hashed, which for an object is the start of its type and size.
- Usage errors in option parsing keep exit 129; that is the options spec's business.

## 7. Seams

- **S002 Object hash** (approved, keep). Contract restated for this spec: start a SHA-1 or SHA-256 hash, feed it bytes,
  finish with a 20- or 32-byte digest; SHA-1 refuses attack input with a distinct error carrying the plain digest and
  the block offset (B10); the digest equals FIPS 180-4's for all other input; fed in pieces equals fed whole. No test
  pseudo; tests use the real hashes.
- **The pre-filter inside black-hash** (B11). This is an optimisation inside the black-hash crate, not a gowonow seam,
  and adds no ID to the catalogue. Within the crate it is swappable, so the user can choose later:
  - **Option A: unavoidable bit conditions (UBCs).** The relations of section 3.4, derived clean from the 2017
    paper's method, evaluated once per block to give the subset of DVs to test. On ordinary data about one block in
    twenty needs one recompression. This is the default.
  - **Option B: no pre-filter.** Every block is tested against all 32 DVs. Each test is about one SHA-1 compression's
    work (i steps back and 80 − i forward), so a checked block costs about 33 compressions in place of 1.
  - Either way the contract is identical results (B11). The crate offers the choice at construction or as a build
    option; no-filter is the behaviour the equivalence test compares against.

## 8. Tests

### Unit tests in black-hash

The existing tests inside `src/sha1dc/` go with that directory; these replace them, written fresh.

- **FIPS vectors** for SHA-1, collision-detecting SHA-1 and SHA-256 (section 3.1), whole and fed in pieces of 1, 7, 63,
  64 and 65 bytes.
- **Fixtures are real collisions:** each pair differs and has the same plain SHA-1.
- **Detection:** each of the four fixtures is refused; the error's digest is the plain SHA-1 (`f92d74e3…` and
  `8ac60ba7…`); the offset is 256 for SHAttered and 576 for SHA-mbles; the result is the same fed in pieces of 7 bytes.
- **Context:** fixture followed by 1,000 random bytes: refused at the same offset. Fixture preceded by
  `blob 320` and a NUL byte: not refused, plain digest.
- **One byte changed** at the first, second, 32nd and 64th byte of the detected block: not refused, plain digest.
- **Ordinary data** (random data of many lengths, all zeros, all ones, the FIPS vectors): plain SHA-1, never refused.
- **DV derivation:** for each of the 32 DVs, the derived DV satisfies the expansion relation over t from −5 to 79; the
  derived δW satisfies it over 16 to 79; DV_{i-5} to DV_{i-1} are zero for its test step i; and the spot values of
  section 3.3 hold.
- **Step inversion:** for random states, blocks and every t, a step forwards then backwards gives the state back.
- **Pre-filter equivalence** (required): on the fixtures, on the fixtures with single bits flipped, and on a few
  megabytes of random blocks, the result (digest, refusal, offset) with the UBC filter equals the result with no
  filter; on each fixture's two collision blocks, II(52,0) is never dropped.
- **The table** (section 3.4): 372 relations over 32 DVs; every relation names words 35 to 64; the filter passes about
  0.05 DVs per random block (between 0.03 and 0.08 over 20,000 seeded random blocks).
- **Speed report** (not in the merge gate): plain SHA-1, checked SHA-1 with and without the pre-filter, on 256 MB.

### Cross-checks (skip where the tool is missing)

- `sha1sum` and `sha256sum` agree on random inputs; the reference git agrees on blob names in SHA-1 and SHA-256
  repositories. These exist in black-hash's `tests/tools_crosscheck.rs` and are kept.

### Differential tests in gowonow (both object formats)

- `hash-object` of the four fixtures and of `printf 'hello\n'`, with and without `-w`: same names as the reference.
- `init --object-format` with `sha1`, `sha256`, `sha512` and `SHA256`, and `GIT_DEFAULT_HASH` with the same values:
  same exit codes and the same `rev-parse --show-object-format` output.
- `rev-parse --verify` with upper-case, mixed-case, 39-digit and 41-digit names: same output and exit codes.
- The in-scope reference scripts for `hash-object` and `cat-file`, in both formats.

### Fuzzer seeds

- Random inputs fed in random pieces: checked SHA-1 equals plain SHA-1, and fed-in-pieces equals whole.
- The fixtures with random single-bit flips and random prefixes and suffixes: refused exactly when the detected block
  and everything before it are unchanged.

## 9. Deliberately left out

- **The hardened digest** of B13: the reference does not use it, and nothing would call it.
- **Reduced-round detection** (also flagging the first block of a pair, whose partner has the same input chaining
  value): the original library has it off by default and the reference does not turn it on; B9's equality of outputs
  already refuses each half of every known attack.
- **Detection for SHA-256:** no practical collision attack exists.
- **Hardware SHA instructions** for collision detection: the test needs the states between steps, which those
  instructions don't give. Plain SHA-1 and SHA-256 may use them later (black-hash's own plan).
- **Other hash functions:** none needed; S002 leaves room for them.

## 10. Open questions

Closed:

- **UBCs** (user): derived now (section 3.4), as an optional pre-filter with a test proving identical results with
  and without it (B11, section 8).
- **File checksums** (user): collision-detecting SHA-1 everywhere, trailing checksums included (B6).
- **The deny rule** (lead): black-hash's `src/sha1dc/` is denied to the implementer session until it is deleted.
- **Error codes:** settled in the register, `specs/errors.md`.

Still open:

1. **black-hash's README** says the error carries a hardened digest that the reference prints. The reference prints
   the plain digest (section 4, observed). The README and the error type change with this rewrite, which is a breaking
   change to black-hash's public error; its version must say so. (Implementers, when they rewrite.)

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. Reserved for this spec's future codes: E01300 to E01329.

| Code | Summary |
|---|---|
| E01001 | SHA-1 input is half of a collision attack |
| E01002 | Not a full hex object name where one is required |
| E01003 | Unknown object format name |
