# Spec: the object model and loose storage

No code, no pseudocode, no identifiers from git's source.

Sources: black-box runs of the reference git 2.47.3 (the sessions below); the hashing spec (`hashing.md`) for the two
hash functions, the format names and hex forms; the compression spec (`compression.md`) for the zlib codec; the
repository spec (`repository.md`) for discovery, `extensions.*` and `core.sharedRepository`.

## 1. Purpose and boundary

This module defines what an object is and how loose objects are stored. It covers:

- object IDs as typed values, in both object formats, their abbreviations and the null ID;
- the four object kinds (blob, tree, commit, tag) and their exact bytes;
- which objects are well formed, and the findings an object check reports when they are not, with each finding's
  default severity, so that `hash-object`, `mktag` and later `fsck` (M3) share one rule book;
- loose objects: their path, their framing, compression through S001, atomic writing, permissions;
- reading damaged objects, and objects whose content does not hash to their name;
- the allocation limit `GIT_ALLOC_LIMIT`;
- the object store seam (S009) as far as loose objects and borrowed object directories go, with what packs (M3) need
  from the contract;
- the repository's object format, as the object layer uses it.

It stops at:

- the hash functions, hex forms, format names and collision detection: `hashing.md` (S002);
- the zlib codec and compression levels: `compression.md` (S001);
- finding a repository, `core.repositoryFormatVersion`, the list of known extensions, and the permission rules of
  `core.sharedRepository`: `repository.md`;
- revision syntax (`HEAD`, `v1^{tree}`, `rev:path`) and ref names: the refs and revision-syntax specs (M2). This spec
  defines only hex IDs and hex abbreviations, which the revision syntax builds on;
- packs, pack indexes, deltas and `fsck` as a command: M3. The object checks defined here are what `fsck` runs on each
  object; walking reachability, reporting format and exit codes of `fsck` are M3's;
- the commands `hash-object`, `cat-file`, `mktree`, `mktag`, `commit-tree` and `var`: `plumbing-objects.md`.

## 2. Observable interface

### 2.1 Files

| Path (under the object directory) | What |
|---|---|
| `xx/yyyy…` | One loose object: `xx` is the first two hex digits of its ID, `yyyy…` the other 38 (SHA-1) or 62 (SHA-256), all lower case. |
| `xx/tmp_obj_<random>` | A loose object being written (B21). Other tools treat files starting `tmp_` as leftovers to clean. |
| `info/alternates` | Borrowed object directories, one a line (B27). |
| `pack/` | Packs (M3). Created by `init`; nothing in M1 writes there. |

The object directory is `<git-dir>/objects`, or `GIT_OBJECT_DIRECTORY` when set (`repository.md`).

### 2.2 Environment variables

| Variable | Meaning |
|---|---|
| `GIT_OBJECT_DIRECTORY` | Use this object directory instead of `<git-dir>/objects`. |
| `GIT_ALTERNATE_OBJECT_DIRECTORIES` | Extra borrowed object directories, separated by `:`, searched after those in `info/alternates` (B27). |
| `GIT_ALLOC_LIMIT` | The largest object content held whole in memory (B33). Unset or `0`: no limit. |

### 2.3 Config keys

| Key | Meaning |
|---|---|
| `extensions.objectFormat` | The repository's object format (B1); validated by `repository.md` B19. |
| `core.looseCompression`, `core.compression` | The level loose objects are compressed at; `compression.md` B12. Default 1. |
| `core.sharedRepository` | Permissions of new loose files and fan-out directories (B23); values and checks in `repository.md` B29. |
| `core.abbrev` | The length abbreviations start from in output (B10). |
| `core.disambiguate` | The default type preference when an abbreviation is ambiguous (B8). |
| `core.fsync`, `core.fsyncMethod`, `core.fsyncObjectFiles` | Whether a new loose file is flushed before its rename; S008 (component `loose-object`). |
| `core.bigFileThreshold` | Size above which whole-content reads are avoided where streaming is possible (B34). |
| `fsck.<finding>` | Severity of one finding, for commands that read it (`mktag` in M1, `fsck` in M3); 3.7 and B39. |

## 3. Formats

### 3.1 Typed values

Each value below is its own type; holding one is proof it is valid.

| Value | Shape | Notes |
|---|---|---|
| Object format | `sha1` or `sha256` (`hashing.md` 2.1) | Every ID and every store carries one. |
| Object ID | A format plus 20 or 32 bytes | IDs of different formats never compare equal and are never mixed in one store. |
| Full hex ID | 40 or 64 hex digits | Parsed case-insensitively, printed lower case (`hashing.md` B3, B4). |
| Abbreviation | 4 to 39 (SHA-1) or 4 to 63 (SHA-256) hex digits | Case-insensitive. Fewer than 4 digits is not an abbreviation (B6). |
| Null ID | All-zero bytes of the format's length | Names no object, ever (B4). |
| Object kind | `blob`, `tree`, `commit`, `tag` | The only kinds a well-formed object has. |
| Literal type name | Any text without NUL: may be empty, contain spaces or upper case | Only for objects written with `--literally` (B19) and read with `--allow-unknown-type`. Kept apart from the kind so that ordinary code cannot meet one. |
| Entry mode | One of five canonical modes (3.3) | A tree read leniently may hold another raw mode, carried as a separate "raw mode" value (B13). |
| Entry name | Non-empty bytes without NUL | Without `/` in a well-formed tree. |
| Loose path | `xx/` plus the rest of the hex | Derived from the ID; never parsed from user text. |
| Identity line | name, email, timestamp, offset (3.5) | |
| Finding | One of the finding IDs of 3.7 | With a severity: fatal, error, warn, info, ignore. |

### 3.2 Framing: what is hashed, what is stored

An object's ID is the hash (in the repository's format) of its framed bytes:

```text
framed  = kind SP size NUL content
kind    = "blob" / "tree" / "commit" / "tag"        ; or a literal type name (B19)
size    = "0" / (%x31-39 *DIGIT)                     ; decimal, the content's length in bytes
content = *OCTET
```

A loose object file is one zlib stream (S001) whose decompressed bytes are exactly `framed`. The stream may use any
compression level; readers must not depend on the bytes the compressor chose. Nothing follows the stream (B30).

Oracle (SHA-1; the framed bytes of `hello\n` and the tree holding it):

```text
$ printf 'hello\n' | git hash-object --stdin
ce013625030ba8dba906f756967f9e9ca394464a
framed bytes hashed:  62 6c 6f 62 20 36 00 68 65 6c 6c 6f 0a       "blob 6\0hello\n"
$ git hash-object -t tree /dev/null            (SHA-1, then SHA-256)
4b825dc642cb6eb9a060e54bf8d69288fbee4904
6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321
$ git hash-object /dev/null                    (SHA-1, then SHA-256)
e69de29bb2d1d6434b8b29ae775ad8c2e48c5391
473a0f4c3be8a93681a267e3b1e9a7dcda1185436fe141f7749120a303721813
```

### 3.3 Blob and tree content

A **blob** is any bytes.

A **tree** is a sequence of entries, nothing between them, nothing after the last:

```text
tree    = *entry
entry   = mode SP name NUL id
mode    = 1*7(%x30-37)        ; octal digits, see below
name    = 1*(%x01-FF)         ; no NUL; in a well-formed tree no "/" either
id      = 20OCTET / 32OCTET   ; the raw ID bytes, by the repository's format
```

| Canonical mode (as written) | Meaning | Kind of the entry's object |
|---|---|---|
| `100644` | regular file | blob |
| `100755` | executable file | blob |
| `120000` | symbolic link (the blob holds the target) | blob |
| `40000` | directory (no leading zero in the stored bytes) | tree |
| `160000` | submodule (gitlink: a commit in another repository) | commit |

Oracle (one entry, SHA-1 and SHA-256):

```text
$ printf '100644 blob ce013625030ba8dba906f756967f9e9ca394464a\tf\n' | git mktree | xargs git cat-file tree | od -An -tx1
 31 30 30 36 34 34 20 66 00 ce 01 36 25 03 0b a8
 db a9 06 f7 56 96 7f 9e 9c a3 94 46 4a
(SHA-256 repository, blob 2cf8d83d…)
 31 30 30 36 34 34 20 66 00 2c f8 d8 3d 9e e2 95
 43 b3 4a 87 72 74 21 fd ec b7 e3 f3 a1 83 d3 37
 63 90 25 de 57 6d b9 eb b4
```

**Order.** Entries are sorted by name, comparing bytes as unsigned values, where a directory entry's name is compared
as if it ended in `/`. So `a.txt` (file) sorts before `a` (directory, compared as `a/`), and `a` (file) sorts before
`a.txt`. Two entries with the same name, whatever their modes, are duplicates.

**Reading a mode.** The mode text is read as octal. To decide what an entry is, readers map any raw mode to a canonical
one: a raw mode whose file-type bits say regular file becomes `100755` if the owner-execute bit is set, else `100644`;
symbolic link becomes `120000`; directory becomes `40000`; anything else (including modes with no file-type bits, such
as `644`) becomes `160000`. Writers write only canonical modes, except `mktree` (`plumbing-objects.md`), which writes
the number it was given in octal without leading zeros.

### 3.4 Commit content

```text
commit     = tree-line *parent-line author-line committer-line *extra-header LF message
             / tree-line *parent-line author-line committer-line *extra-header      ; no message at all
tree-line  = "tree" SP hex-id LF
parent-line= "parent" SP hex-id LF
author-line= "author" SP identity LF
committer-line = "committer" SP identity LF
extra-header = key SP value LF *(SP continuation LF)     ; key: no SP, no LF; continuation lines start with one SP
message    = *OCTET
hex-id     = 40HEXDIG / 64HEXDIG                          ; full ID of the repository's format
```

- Header order is fixed: one `tree`, any number of `parent` (order is meaningful; a merge has two or more), exactly one
  `author`, exactly one `committer`, then extra headers in any order. Headers end at the first empty line; the message
  is everything after it, kept byte for byte.
- Extra headers we write or read by name:
  - `encoding <name>`: the message's character encoding when it is not UTF-8 (written by `commit-tree` when
    `i18n.commitEncoding` names another encoding; `plumbing-objects.md` B40).
  - `gpgsig`: a signature of the commit in a SHA-1 repository, and `gpgsig-sha256` in a SHA-256 repository. The value
    is the armoured signature, its lines after the first carried as continuation lines (each prefixed by one space).
    Writing and checking signatures is M5 (S025); the signed payload is the commit's bytes without the signature
    header.
  - `mergetag`: an embedded tag object (its full bytes as continuation lines), written by merges of signed tags (M6).
  - Any other key is carried through unchanged and never dropped by a rewrite we do not intend.
- Repeated headers: `parent` repeats; `author` and `committer` must not (3.7); extra headers may repeat.

### 3.5 Identity line

How identities are chosen and cleaned is `dates-idents.md`'s; this is the line as stored.

```text
identity  = name SP "<" email ">" SP timestamp SP offset
name      = *(any byte except LF, "<", ">")    ; may be empty in objects we read; trimmed of crud when written
email     = *(any byte except LF, "<", ">")    ; may be empty
timestamp = "0" / (%x31-39 *DIGIT)             ; seconds since the epoch, at most 2^63 - 1
offset    = ("+" / "-") 4DIGIT                 ; hours and minutes east of UTC, as written; "-0700"
```

The offset's digits are not range-checked (`-1260` is accepted). The same line is used by tags (`tagger`) and, with
other keywords, by reflogs (M2).

### 3.6 Tag content

```text
tag       = object-line type-line tag-line [tagger-line] [LF message]
object-line = "object" SP hex-id LF
type-line = "type" SP kind LF
tag-line  = "tag" SP tag-name LF
tagger-line = "tagger" SP identity LF
message   = *OCTET
```

- Headers in exactly this order. `tagger` is missing only in very old tags. Nothing else may come between the tagger
  and the empty line in a well-formed tag (finding `extraHeaderEntry`, ignored by default but checked by `mktag`).
- The tag name must make `refs/tags/<tag-name>` a valid ref name (the refs spec, M2: no `..`, no component starting
  with `.`, no control characters, space, `~`, `^`, `:`, `?`, `*`, `[`, `\`, no `@{`, not ending in `/`, `.` or
  `.lock`, not the single name `@`).
- A signed tag carries its signature at the end of the message (an armoured block); in a SHA-256 repository a signature
  over another format's bytes may also appear as a `gpgsig` style header (M7). Signing is M5.
- A tag may name an object of any kind, including another tag.

### 3.7 Findings: the rule book for object checks

An object check reads one object's content and reports findings. Each finding has an ID (the user-visible name used in
`fsck.<ID>` config and in `fsck` output; matched case-insensitively in config) and a default severity. Severities:

- **fatal:** the object cannot be read further; the check stops; cannot be lowered by config;
- **error:** the object is malformed;
- **warn:** the object is legal but suspicious;
- **info:** reported as a warning, but never counted as a failure by `fsck`;
- **ignore:** not reported.

A **strict** check raises every warn to error. Which commands are strict, and what they do with each severity, is told
in their own specs (`hash-object` and `mktag` in `plumbing-objects.md`; `fsck` in M3).

Each finding has its own code number (section 6) so that every command that reports it uses the same code. The
letter follows how it is reported: `error[E011nn]` when it counts as an error (fatal and error severities, and any
finding a strict check or a command treats as failing), `warning[W011nn]`, with the same number, when it is reported
as a warning (warn and info severities where the command does not fail on them, such as `mktag --no-strict`). The
code column below gives the E form; every finding that config can lower has the W form too (all but E01100 and
E01101, which are fatal).

| Code | ID | Default | Kind | When |
|---|---|---|---|---|
| E01100 | `nulInHeader` | fatal | commit, tag | A NUL byte before the first empty line (or, with no empty line, anywhere). |
| E01101 | `unterminatedHeader` | fatal | commit, tag | No empty line, and the content does not end with LF (includes empty content). |
| E01102 | `badDate` | error | commit, tag | An identity's timestamp is missing, not digits, or not followed by exactly one space. |
| E01103 | `badDateOverflow` | error | commit, tag | The timestamp is more than 2^63 − 1. |
| E01104 | `badEmail` | error | commit, tag | The email has no closing `>` before the end of line, or holds a second `<`. |
| E01105 | `badName` | error | commit, tag | A `>` comes before any `<`. |
| E01106 | `badObjectSha1` | error | tag | The `object` line's ID is not a full hex ID followed by LF. |
| E01107 | `badParentSha1` | error | commit | A `parent` line's ID is not a full hex ID followed by LF. |
| E01108 | `badTimezone` | error | commit, tag | The offset is not sign and four digits followed directly by LF. |
| E01109 | `badTree` | error | tree | The tree cannot be parsed: a malformed mode (not all octal digits, or empty), a missing NUL, an empty name, or an ID cut short. |
| E01110 | `badTreeSha1` | error | commit | The `tree` line's ID is not a full hex ID followed by LF. |
| E01111 | `badType` | error | tag | The `type` line names no kind. |
| E01112 | `duplicateEntries` | error | tree | Two entries share a name (3.3), consecutive or not. |
| E01113 | `missingAuthor` | error | commit | No `author` line after the tree and parents. |
| E01114 | `missingCommitter` | error | commit | No `committer` line straight after the author. |
| E01115 | `missingEmail` | error | commit, tag | No `<` on the identity line. |
| E01116 | `missingNameBeforeEmail` | error | commit, tag | The identity starts with `<`. |
| E01117 | `missingObject` | error | tag | The first line is not `object `. |
| E01118 | `missingSpaceBeforeDate` | error | commit, tag | The `>` is not followed by a space. |
| E01119 | `missingSpaceBeforeEmail` | error | commit, tag | The `<` is not preceded by a space. |
| E01120 | `missingTag` | error | tag | The `tag` line has no LF (content ends inside it). |
| E01121 | `missingTagEntry` | error | tag | No `tag ` line after the type. |
| E01122 | `missingTree` | error | commit | The first line is not `tree `. |
| E01123 | `missingType` | error | tag | The `type` line has no LF. |
| E01124 | `missingTypeEntry` | error | tag | No `type ` line after the object line. |
| E01125 | `multipleAuthors` | error | commit | More than one `author` line. |
| E01126 | `treeNotSorted` | error | tree | Entries out of the order of 3.3. |
| E01127 | `unknownType` | error | any | The object's header names no kind (`fsck`, M3). |
| E01128 | `zeroPaddedDate` | error | commit, tag | The timestamp starts with `0` and is not exactly `0`. |
| E01129 | `gitmodulesMissing` | error | tree | A `.gitmodules` entry (B38) names a blob that cannot be read. |
| E01130 | `gitmodulesBlob` | error | tree | A `.gitmodules` entry names a non-blob. |
| E01131 | `gitmodulesLarge` | error | blob | A `.gitmodules` blob too big to read whole (B33). |
| E01132 | `gitmodulesName` | error | blob | A submodule name that is empty or has a `..` path component (`/` and `\` both separate). |
| E01133 | `gitmodulesSymlink` | error | tree | A `.gitmodules` entry is a symbolic link. |
| E01134 | `gitmodulesUrl` | error | blob | A submodule URL that could inject options or escape its root (B38). |
| E01135 | `gitmodulesPath` | error | blob | A submodule path starting with `-`. |
| E01136 | `gitmodulesUpdate` | error | blob | A submodule `update` setting starting with `!` (a command). |
| E01137 | `gitattributesMissing` | error | tree | A `.gitattributes` entry names a blob that cannot be read. |
| E01138 | `gitattributesLarge` | error | blob | A `.gitattributes` blob over 100 MiB. |
| E01139 | `gitattributesLineLength` | error | blob | A `.gitattributes` line of 2048 bytes or more. |
| E01140 | `gitattributesBlob` | error | tree | A `.gitattributes` entry names a non-blob. |
| E01141 | `emptyName` | warn | tree | An entry with an empty name (reported where `badTree` did not stop the check). |
| E01142 | `fullPathname` | warn | tree | An entry name containing `/`. |
| E01143 | `hasDot` | warn | tree | An entry named `.`. |
| E01144 | `hasDotdot` | warn | tree | An entry named `..`. |
| E01145 | `hasDotgit` | warn | tree | An entry whose name a filesystem could take for `.git` (B37). |
| E01146 | `nullSha1` | warn | tree | An entry whose ID is the null ID. |
| E01147 | `zeroPaddedFilemode` | warn | tree | A mode written with a leading `0`. |
| E01148 | `nulInCommit` | warn | commit | A NUL byte anywhere in the commit (the message included). |
| E01149 | `largePathname` | warn | tree | An entry name longer than 4096 bytes (the limit is set by `fsck.largePathname=<severity>:<n>`). |
| E01150 | `badFilemode` | info | tree | A mode that is not canonical (3.3). Under a strict check, `100664` also counts. |
| E01151 | `gitmodulesParse` | info | blob | A `.gitmodules` blob that is not valid config syntax. |
| E01152 | `gitignoreSymlink` | info | tree | A `.gitignore` entry is a symbolic link. |
| E01153 | `gitattributesSymlink` | info | tree | A `.gitattributes` entry is a symbolic link. |
| E01154 | `mailmapSymlink` | info | tree | A `.mailmap` entry is a symbolic link. |
| E01155 | `badTagName` | info | tag | The tag name fails the ref-name rule of 3.6. |
| E01156 | `missingTaggerEntry` | info | tag | No `tagger` line. |
| E01157 | `extraHeaderEntry` | ignore | tag | Anything but the empty line follows the tagger line. |

The two ref findings of `fsck` (bad ref names and ref file types) belong to the refs spec.

## 4. Behaviour rules

### Object format

- **B1. The repository's format.** Given a repository, when it is opened, then its object format is
  `extensions.objectFormat` (the last value wins) if set, else SHA-1. The value is validated by `repository.md` B19
  (E00109). Every ID the repository reads or writes has that format; an ID of the other format is refused where it is
  given (E01002 from `hashing.md` when its length is wrong).
- **B2. New repositories.** Given `init` with no format chosen, then the format is SHA-256 (`repository.md` B25).
  Reading SHA-1 repositories is fully supported; nothing converts them in M1.
- **B3. Outside a repository.** Given a command that hashes without a repository (`hash-object` without `-w`), then
  the format is the first of: the command's `--object-format=<name>`; `GIT_DEFAULT_HASH`; SHA-256 (decided by the
  user, following B2). An unknown name in either is E01003. This is a deliberate difference: the reference always
  uses SHA-1 there and ignores `GIT_DEFAULT_HASH`; the differential harness sets `GIT_DEFAULT_HASH=sha1` on our side in
  SHA-1 mode, so the comparisons line up (`plumbing-objects.md` B5).

### IDs and abbreviations

- **B4. The null ID.** Given the null ID, when looked up, then it is never found (no store holds it); it is not an
  error to ask.
- **B5. Full hex.** Given exactly 40 (SHA-1 repository) or 64 (SHA-256) hex digits in either case, when resolved, then
  that is the ID, whether or not the object exists.
- **B6. Abbreviation shape.** Given 4 to one-less-than-full hex digits, then it is an abbreviation. Fewer than 4 digits,
  or any non-hex character, is not an ID at all (the revision-syntax spec then tries other meanings; in M1 the result
  is E01010).
- **B7. Resolving an abbreviation.** Given an abbreviation, then the candidates are every object in every store
  (loose, borrowed, and in M3 packed, each object once) whose hex starts with it, plus the empty tree (B15). No
  candidates: E01010. One: that ID. More than one: B8.
- **B8. Disambiguation.** Given several candidates and a type preference (the command's, else `core.disambiguate`),
  then only candidates of that preference remain: `commit` (commits), `committish` (commits, and tags that lead to a
  commit), `tree` (trees), `treeish` (trees, commits, tags that lead to either), `blob` (blobs), `none` (all). One left:
  that ID. Otherwise E01011, followed by hint lines listing every candidate (its abbreviation and kind; for a commit
  also its date and subject, for a tag its date and name), sorted by kind then ID, then E01010 for the name. An
  unknown `core.disambiguate` value is a config error (`config` spec).
- **B9. Abbreviations in output.** Given an ID to print abbreviated, then the length starts at the configured length
  (B10) and grows one digit at a time until no other object in any store shares the prefix. Never below 4, never above
  the full length.
- **B10. The configured length.** `core.abbrev` is `auto` (the default), a number from 4 to the full length, or false
  (`no`, `false`, `off`, `0` mean full length). `auto` means: take the number of objects in packs (loose objects are not
  counted), let h be the position of its highest set bit counting from 0 (0 for no objects), and use
  ceil((h + 1) / 2) digits, but at least 7. A number below 4 is a config error.

### Reading

- **B11. Info without content.** Given an ID, when its kind and size are asked, then they come from the header alone
  (B12): a loose object's stream is decompressed only far enough to read the header (`compression.md` B4).
- **B12. The header.** Given a loose object's decompressed bytes, then they must start with a kind (or, when the caller
  allows unknown types, any type name), one space, a size in decimal without leading zeros (`0` alone is allowed) that
  fits in 63 bits, and a NUL, within the first 32 bytes for a known kind. Anything else is E01014 (header malformed).
  A well-formed header with a type name that is no kind is E01015, unless the caller allows unknown types.
- **B13. Lenient structure.** Given a tree read for use (not for checking), then entries are parsed by 3.3 with modes
  mapped to canonical ones; a tree that cannot be parsed (an empty name, a bad mode, a truncated ID) fails the read
  with `badTree`'s code (E01109) naming the tree. Commits and tags read for use need only what their user needs (the
  history specs say what).
- **B14. Content.** Given an ID, when its content is read whole, then the stream is decompressed with the header's
  size as the maximum (`compression.md` B5), and the content must be exactly that size: more is E01007 (from the
  codec), fewer is E01016. A stream that is corrupt or cut short is E01004 or E01005.
- **B15. The empty tree.** Given the empty tree's ID of the repository's format (3.2), then it always exists, with kind
  tree and size 0, whether or not any store holds it. The empty blob has no such exemption.
- **B16. Checked and unchecked reads.** Given a read, then the caller says whether it is checked. A checked read hashes
  the framed bytes it read and, if they do not hash to the ID asked for, fails with E01017 naming both IDs. An
  unchecked read returns the content as stored. Which commands check is fixed per command, to keep the reference's
  machine-readable output (reads stay as lax as the reference's, decided by the user): in M1, `cat-file` reads
  unchecked, and `mktag` checks the object it tags. Later specs say
  which of their reads are checked; the reference checks when it parses an object to resolve a name or to show it, and
  not when it walks parents or reads trees.
- **B17. Peeling.** Given an object and a wanted kind, then a tag is replaced by the object it names, repeatedly, and
  a commit is replaced by its tree when a tree is wanted, until the object is of the wanted kind (done) or cannot lead
  to it (E01020). Each tag read while peeling is checked against its ID only if the read is checked (B16). A tag met a
  second time while peeling one name is E01019, whose message contains the words "tag cycle"; the walk never loops.

### Writing

- **B18. Framing on write.** Given content and a kind, when written, then the framed bytes (3.2) are hashed and
  compressed at the loose level (`compression.md` B12) into one stream.
- **B19. Literal types.** Given a literal type name (from `hash-object --literally -t <name>`), then the name is used as
  is in the frame (it may be any text without NUL, even empty, or containing spaces, or upper case). Such objects are
  hashed and written but are not of any kind; reading them needs `--allow-unknown-type`.
- **B20. Existing objects.** Given an object to write that any store already holds (a loose file present, or in M3 a
  pack), then nothing is written; the existing loose file's modification time is set to now (so that pruning treats it
  as new). The same holds for a borrowed directory's file. If the time cannot be updated (a read-only borrowed
  directory), the object is written locally as if it were absent. The existing file is not verified.
- **B21. Atomic write.** Given a new loose object, then: create the fan-out directory if missing (mode as B23); create
  a temporary file named `tmp_obj_` plus six random characters (S004) in that directory, exclusively, with mode 0444
  less the umask; write the stream; flush it if `core.fsync` asks (S008); close; then link it to its final name and
  remove the temporary name, or, where links are not possible, rename it into place. If the final name already exists
  at that moment (another writer won), the temporary file is removed and the write counts as done.
- **B22. Write failures.** Given a failure to create the temporary file because of permissions, then E01024 naming the
  object directory, exit 128; any other failure to create, write, flush or rename is E01025 with the system's reason.
  On every failure the temporary file is removed and no file appears under the final name.
- **B23. Permissions.** Given `core.sharedRepository` unset or `umask`, then loose files get 0444 less the umask and
  directories 0777 less the umask. Otherwise the rules of `repository.md` B29 apply, with loose files treated as
  read-only (no write bit for anyone). Oracle with umask 022:

```text
core.sharedRepository   fan-out dir   loose file
(unset), umask, false   755           444
group, true, 1          2775          444
all, world, everybody, 2  2775        444
0640                    2750          440
0660                    2770          440
0600, 0700              700           400
0755                    2755          444
0777                    2777          444
```

  A failure to set these permissions is E01026, exit 128.
- **B24. No partial objects.** Given any interruption, then a reader sees either no file or a complete one under the
  final name. Temporary files left by a crash are only ever cleaned by `prune` (M3).
- **B25. What is hashed is what is written.** Given streaming input (a large file), then the bytes hashed and the bytes
  compressed are the same single pass; the ID is known only at the end, so the temporary file is named before the ID.
- **B26. SHA-1 attacks.** Given content whose SHA-1 framing is half of a collision attack, then nothing is written and
  the command fails with E01001 (`hashing.md`).

### Stores

- **B27. Borrowed directories.** Given `info/alternates`, then each line is a path to another object directory: empty
  lines and lines starting with `#` are skipped; a line starting with `"` is C-quoted (`plumbing-objects.md` 3.1); a
  relative path is relative to the object directory holding the file. `GIT_ALTERNATE_OBJECT_DIRECTORIES` adds more,
  separated by `:` (relative paths there are relative to the current directory). A borrowed directory's own
  `info/alternates` is read too. The same directory (after making paths absolute and normal) is used once; a chain
  that comes back is not followed again. A directory that does not exist gives an E01028 error line and is
  skipped; the command goes on.
- **B28. Nesting.** Given chains of borrowed directories, then alternates files are read to a depth of five beyond the
  repository's own (the repository's file is depth 0); a file at depth 6 is not read, with E01027 (error, the command
  goes on).

```text
a0 → a1 → a2 → a3 → a4 → a5 → a6 (each line is one alternates file)
$ git -C a0 cat-file -t <blob only in a6>
blob
$ echo ../../a0/objects > a6/objects/info/alternates; git -C a0 cat-file -t <blob only in a5>
error: <...>/a6/objects: ignoring alternate object stores, nesting too deep
blob
```

- **B29. Search order.** Given a lookup, then the stores are searched: the repository's own packs (M3), its loose
  objects, then each borrowed directory in order (its packs, then its loose objects). The first that has the object
  answers. Enumeration (all objects, abbreviation candidates) visits every store and gives each ID once.

### Damage and hostile input

- **B30. Trailing data.** Given a loose file with bytes after its zlib stream ends, then a read for use ignores them
  (the content is complete and correct), and an object check (`fsck`, M3) reports E01018. This keeps `cat-file`'s
  output as the reference's (decided by the user).
- **B31. Empty file.** Given a loose file of zero bytes, then the object is treated as missing for lookups, and E01013
  naming the file is reported (as an error line) each time it is read.
- **B32. Stray files.** Given files in the object directory that do not match the loose path shape (a two-digit lower
  case hex directory holding a file of exactly the remaining digits, lower case), then lookups and enumeration ignore
  them.

### Limits

- **B33. The allocation limit.** Given `GIT_ALLOC_LIMIT` (a number, optionally followed by `k`, `m` or `g` in either
  case, meaning 2^10, 2^20, 2^30; `0` means no limit), then any read that would hold more than that many bytes of one
  object's content in memory at once fails with E01022, naming the size and the limit, exit 128. Streaming reads (a
  blob copied to output, hashed, or compressed a piece at a time) are not limited. An unreadable value is E01023, exit
  128, when the variable is first needed. A `.gitmodules` blob over the limit is `gitmodulesLarge`.
- **B34. Streaming.** Given a blob to output, hash or copy, then it is streamed in pieces, never read whole, whatever
  its size; whole reads are for trees, commits and tags, and for blobs whose content must be parsed. (In M3, blobs over
  `core.bigFileThreshold` written by `hash-object -w` and `add` go to a pack of their own instead of a loose file.)

```text
$ GIT_ALLOC_LIMIT=1500k git cat-file blob <2,000,000-byte blob> | wc -c
2000000
$ GIT_ALLOC_LIMIT=1500k git cat-file -p <commit of 2,000,097 bytes>
fatal: attempting to allocate 2000098 over limit 1536000
$ echo $?
128
$ GIT_ALLOC_LIMIT=abc git cat-file -s <blob>
fatal: failed to parse GIT_ALLOC_LIMIT
```

### Object checks

- **B35. Running a check.** Given content, a kind and the check's options (strict or not, severities from config),
  then the check of 3.7 for that kind runs and reports each finding at its severity, in the order below; ignored
  findings are not reported. For commits and tags, the check stops at the first finding that the caller says stops it
  (`hash-object` and `mktag` stop at the first reported finding; a fatal finding always stops it). For trees, every
  entry is examined and then each tree finding is reported once.
- **B36. Order of tree findings.** Per entry, as met: `gitmodulesSymlink`, `gitattributesSymlink`, `gitignoreSymlink`,
  `mailmapSymlink` (one report per offending entry). Then once each, in this order: `nullSha1`, `fullPathname`,
  `emptyName`, `hasDot`, `hasDotdot`, `hasDotgit`, `zeroPaddedFilemode`, `badFilemode`, `duplicateEntries`,
  `treeNotSorted`, `largePathname`. A tree that cannot be parsed reports `badTree` and nothing after it. Commit order:
  header findings, `missingTree`, `badTreeSha1`, `badParentSha1`, the author's identity findings, `missingAuthor` or
  `multipleAuthors`, `missingCommitter`, the committer's identity findings, `nulInCommit`. Tag order: header findings,
  `missingObject`, `badObjectSha1`, `missingTypeEntry`, `missingType`, `badType`, `missingTagEntry`, `missingTag`,
  `badTagName`, `missingTaggerEntry` or the tagger's identity findings, `extraHeaderEntry`. Identity findings, in order:
  `missingNameBeforeEmail`, `badName`, `missingEmail`, `missingSpaceBeforeEmail`, `badEmail`,
  `missingSpaceBeforeDate`, `badDate` (no digit after spaces and tabs), `zeroPaddedDate`, `badDateOverflow`, `badDate`
  (not followed by one space), `badTimezone`. The tree, parent and object lines' IDs accept hex in either case.
- **B37. Names a filesystem takes for `.git`.** Given an entry name, then `hasDotgit` applies when any of these holds:
  - **case-insensitive and HFS+-ignorable:** after removing the code points U+200C to U+200F, U+202A to U+202E,
    U+206A to U+206F and U+FEFF wherever they appear, the name is `.git` in any case, optionally followed by `/` (a name
    that is not valid UTF-8 never matches; U+200B is not ignored);
  - **NTFS:** the name starts with `.git` or `git~1` (any case), and what follows is any run of spaces and dots (perhaps
    none) and then the end of the name, a `:` (an alternate data stream), a `/` or a `\`;
  - **after a backslash:** the part after any `\` in the name satisfies the NTFS rule.
- **B38. Special files.** Given an entry name that a filesystem could take for `.gitmodules`, `.gitattributes`,
  `.gitignore` or `.mailmap` (the HFS+ rule of B37 with that name; or the NTFS rule: the name in any case followed by
  nothing or spaces and dots up to the end or a `:`; or the first six letters of the name, `~`, a digit 1 to 4; or the
  NTFS short-name forms `gi7eba~N` for `.gitmodules`, `gi7d29~N` for `.gitattributes`, `gi250a~N` for `.gitignore`,
  `maba30~N` for `.mailmap`, where `~N` is `~`, a digit 1 to 9 and then only digits, all within eight characters, any
  case; and for `.gitmodules` also after a backslash), then:
  - a symbolic link gives the matching symlink finding (`.gitmodules`: error; the others: info);
  - for `.gitmodules` and `.gitattributes` not a link, the entry's object is remembered and checked once the check is
    finished: missing → `gitmodulesMissing` / `gitattributesMissing`; not a blob → `gitmodulesBlob` /
    `gitattributesBlob`; else its content is checked:
    - `.gitattributes`: over 100 MiB → `gitattributesLarge`; a line of 2048 bytes or more → `gitattributesLineLength`
      (once per blob);
    - `.gitmodules`: read as config text (the config spec's syntax); unparseable → `gitmodulesParse`; for every key in
      a `submodule.<name>.*` section with a subsection: a bad name (`gitmodulesName`, reported again for each key of
      that section); `path` starting with `-` (`gitmodulesPath`); `update` starting with `!` (`gitmodulesUpdate`);
      `url` (`gitmodulesUrl`) when it starts with `-`; or, for a relative URL (starting `./` or `../`, either slash) or
      a `git://` URL, when its percent-decoding contains a newline, or when it starts with one or more `../` and the
      next character is `:` or `/`; or, for an `http`, `https`, `ftp` or `ftps` URL (also in the `<scheme>::<url>`
      form), when it cannot be normalised (the URL rules of M8) or its normalised and decoded form contains a newline.
      Other keys (such as `branch`) are not checked.
  The deferred checks run against the repository's stores; without a repository they are skipped.
- **B39. Severities from config.** Given `fsck.<ID>=<severity>` (`error`, `warn`, `info`, `ignore`) for a command that
  reads it, then that finding has that severity. An unknown ID is E01029; an unknown severity is E01030; lowering a
  fatal finding to anything but error is E01031; each exit 128 when the config is read. `fsck.largePathname` also
  takes `<severity>:<n>` to set the length limit.

## 5. Edge cases and hostile input

- **Truncated loose file.** The header may still be readable, so kind and size succeed (B11); reading the content
  fails with E01005 (or E01004), exit 128. `cat-file -s` on a file damaged inside its first bytes fails (t1060).
- **Not zlib.** E01004 for the stream, then the object is treated as unreadable: `cat-file -t` fails with E01012,
  `cat-file -p` with E01010, and `--batch-check` prints `<id> missing` and carries on (`plumbing-objects.md`).
- **Header damage** (`blob 06`, two spaces, no NUL within 32 bytes, a size that overflows): E01014; the object is
  treated as unreadable, as above.
- **Size disagreement** (header says 7, content has 6 or 8 bytes): E01016 or E01007. The reference prints what it
  inflated and exits 0; we refuse (section 9).
- **A file holding another object** (the hostile "misnamed" case): unchecked reads return what is there, as the
  reference does; checked reads fail with E01017. Hash mismatches never loop or crash.
- **A tag that tags itself** (a loose tag whose content names its own ID, or a chain that returns): peeling stops with
  E01019 ("tag cycle"), exit 128, never loops, never exhausts memory.
- **An object of unknown type**: kind and size fail with E01015 unless unknown types are allowed; content reads fail
  with E01015 always.
- **Huge sizes in a header**: never trusted for allocation beyond the allocation limit; the codec's maximum stops a
  stream that expands past the header's size.
- **Stray, uppercase or temporary files** in fan-out directories: ignored (B32).
- **Empty input, NUL bytes, invalid UTF-8**: blobs take any bytes; tree names take any bytes but NUL; commit and tag
  checks report NULs (`nulInHeader`, `nulInCommit`).
- **Borrowed directories that loop or nest deeply**: each used once; depth limited (B28).
- **Read-only object directory**: E01024 (t0004).

## 6. Messages and exit codes

Our wording; `<…>` is filled in. Exit 128 means the command stops; "continues" means an error line and the command
goes on. The last column gives the reference's standard-error line(s) that each code stands for, as a guide for
`tests/support/messages.map`; lines marked "(skip)" are secondary.

| Code | When | Message (our wording) | Exit | Reference says |
|---|---|---|---|---|
| E01010 | A name resolves to no object | `error[E01010]: '<name>' names no object` | 128 | `fatal: Not a valid object name <name>`; `fatal: not a valid object name <name>` |
| E01011 | An abbreviation matches several objects | `error[E01011]: '<prefix>' is ambiguous: <n> objects start with it` | (then E01010) | `error: short object ID <prefix> is ambiguous`; `hint: …` (skip) |
| E01012 | An object asked for by full ID is not in any store | `error[E01012]: object <id> is not in this repository` | 128 | `fatal: git cat-file: could not get object info`; `fatal: could not read tagged object '<id>'` |
| E01013 | A loose file is empty | `error[E01013]: the loose object file <path> is empty` | continues | `error: object file <path> is empty` |
| E01014 | A loose header is malformed | `error[E01014]: object <id> has a malformed header` | continues, then the caller's code | `error: unable to parse <id> header`; `error: header for <id> too long, exceeds 32 bytes`; `error: unable to unpack <id> header` (after a codec error: skip) |
| E01015 | An object's type is no kind | `error[E01015]: object <id> has the unknown type '<type>'` | 128 | `fatal: invalid object type` |
| E01016 | Content shorter than the header's size | `error[E01016]: object <id> holds <n> bytes but its header says <m>` | 128 | (the reference accepts) |
| E01017 | Content does not hash to its name | `error[E01017]: object <id> is corrupt: its content hashes to <other>` | 128 | `error: hash mismatch <id>` |
| E01018 | Bytes after a loose object's stream | `error[E01018]: <n> stray bytes follow the object in <path>` | continues | `error: garbage at end of loose object '<id>'` |
| E01019 | Peeling meets a tag again | `error[E01019]: tag cycle: <id> leads back to itself` | 128 | (the reference loops) |
| E01020 | An object is not of the kind needed | `error[E01020]: <id> is a <kind>, not a <wanted>` | 128 | `fatal: <id> is not a valid '<kind>' object`; `fatal: git cat-file <name>: bad file` |
| E01021 | A type name given by the user is no kind | `error[E01021]: '<name>' is not an object type (blob, tree, commit or tag)` | 128 | `fatal: invalid object type "<name>"` |
| E01022 | An object is over the allocation limit | `error[E01022]: object needs <n> bytes in memory, over GIT_ALLOC_LIMIT (<limit>)` | 128 | `fatal: attempting to allocate <n> over limit <limit>` |
| E01023 | `GIT_ALLOC_LIMIT` is unreadable | `error[E01023]: GIT_ALLOC_LIMIT is '<value>'; give a size such as 500m, or 0 for none` | 128 | `fatal: failed to parse GIT_ALLOC_LIMIT` |
| E01024 | No permission to add objects | `error[E01024]: cannot add objects to <dir>: permission denied` | 128 | `error: insufficient permission for adding an object to repository database <dir>` |
| E01025 | Writing a loose object failed | `error[E01025]: cannot write object file <path>: <reason>` | 128 | `error: unable to create temporary file: <reason>`; `error: unable to write file <path>` |
| E01026 | Shared permissions could not be set | `error[E01026]: cannot set shared permissions on <path>: <reason>` | 128 | `error: unable to set permission to '<path>'`; `fatal: Could not make <path> writable by group` |
| E01027 | Borrowed directories nest too deep | `error[E01027]: not reading <dir>'s alternates: borrowed directories nest more than five deep` | continues | `error: <dir>: ignoring alternate object stores, nesting too deep` |
| E01028 | A borrowed directory does not exist | `error[E01028]: borrowed object directory <dir> does not exist (listed in <file>)` | continues | `error: object directory <dir> does not exist; check .git/objects/info/alternates` |
| E01029 | `fsck.<ID>` names no finding | `error[E01029]: fsck.<ID>: no check is called '<ID>'` | 128 | `fatal: Unhandled message id: <id>` |
| E01030 | `fsck.<ID>` has an unknown severity | `error[E01030]: fsck.<ID>: '<value>' is not error, warn, info or ignore` | 128 | `fatal: Unknown fsck message type: '<value>'` |
| E01031 | A fatal finding lowered | `error[E01031]: fsck.<ID>: '<ID>' cannot be lowered from error` | 128 | `fatal: Cannot demote <id> to <severity>` |

Findings (3.7). Each is reported by the command running the check, in that command's form (for example
`error[E01112]: object fails check: duplicateEntries: two entries named '<name>'`); the finding ID always appears in the
message, since config and tests use it. The reference's lines are `<prefix>: <ID>: <text>`, where the prefix is the
command's (section 6 of `plumbing-objects.md`).

E01100 to E01157 are the findings, one number each, as listed in 3.7; reported as warnings they are W01102 to
W01157, the same numbers (3.7).

Codes reused from other M1 specs: E01001 (SHA-1 attack), E01002 (not a full hex name), E01004 and E01005 (corrupt or
cut-short stream; the reference says `error: inflate: data stream error (<detail>)`, then
`fatal: unable to stream <id> to stdout`), E01007 (stream longer than the header), E00109 (bad
`extensions.objectFormat`), E00303 and E00304 (bad `core.sharedRepository`).

## 7. Seams

- **S009 Object store** (`seams/catalogue.md`). The M1 contract, for loose objects and borrowed directories:
  - **exists(id):** whether any store holds it (the empty tree always; the null ID never).
  - **info(id):** kind (or literal type name, when allowed) and size, from the header only; plus, for `cat-file`'s
    `%(objectsize:disk)` and `%(deltabase)`, the bytes the object takes in its store (a loose file's size) and its delta
    base (the null ID for loose objects).
  - **read(id, checked or not):** whole content, under the allocation limit; or a **stream** of it in pieces, which
    ends with an error if the stored bytes turn out damaged after some pieces were given.
  - **write(kind or literal name, content or stream):** returns the ID; does nothing but refresh the time if present.
  - **enumerate():** every ID in every store, each once, in no promised order; and **with_prefix(hex prefix):** the
    IDs starting with it, for abbreviations.
  - **stores():** the stores searched, in order (B29), for diagnostics.
  - **Errors:** missing (E01012), corrupt (with which file: E01004, E01005, E01007, E01013, E01014, E01015, E01016,
    E01017), over the limit (E01022), write failures (E01024, E01025, E01026).
  - **Room for packs (M3):** info's disk size and delta base must come from the store that answered; reads may come
    from a pack (with delta resolution and a base cache inside the on-disk store); enumeration must merge packs and
    loose objects without duplicates and may be asked for pack order (`--unordered`); writes may be asked to go into a
    new pack (big blobs, bulk writes); a failed lookup may re-scan the pack directory once before saying missing
    (another process may have repacked); `exists` must be cheap enough to call per object in a walk.
  - **Implementations:** the on-disk store; the in-memory store (the test pseudo; strict about unexpected writes when
    told); later the translated view (S035).
- **S001 Compression codec** for every stream (`compression.md`); the header is read with the codec's prefix mode.
- **S002 Object hash** for IDs and checked reads (`hashing.md`).
- **S004 Random source** for temporary names.
- **S008 Durable writes** for the flush before linking; loose objects are the `loose-object` component.

Concrete, not seams: the framing, the tree parser and writer, the object checks, the `.git` name rules, the
abbreviation logic, the permission computation.

## 8. Tests

Differential tests (both object formats where the test allows):

- `hash_object`, `cat_file`, `cat_file_reads_what_git_wrote`: framing, IDs, abbreviations, the empty tree, loose
  writes and their bytes once decompressed.
- `hash_object_checks_objects`: every finding of 3.7, their order (B36), the deferred `.gitmodules` and
  `.gitattributes` checks, strictness.
- `objects_of_the_wrong_type`: peeling and wrong kinds (B17), E01020.
- `hostile::tags_that_tag_themselves_end`: tag cycles end with "tag cycle" (B17).
- `hostile::objects_that_are_not_what_they_are_named`: checked and unchecked reads (B16).
- `hostile::big_blobs_fit_under_the_allocation_limit`: B33, B34.

The reference's `t/` scripts for this area (from `tools/parity/scope.txt`): `t1006-cat-file`, `t1007-hash-object`,
`t1050-large`, `t1060-object-corruption`, `t1450-fsck` (the per-object checks; the rest is M3), `t1451-fsck-buffer`,
`t1016-compatObjectFormat` (reading both formats; translation is M7), `t1301-shared-repo`, `t0004-unwritable`,
`t3300-funny-names` (tree names).

Unit tests:

- tree order: `a.txt` file before `a` directory; `a` file before `a.txt`; duplicates far apart (`a`, `a.txt`, `a/`).
- every finding: one minimal object that triggers it and nothing else; one object that triggers all tree findings in
  the order of B36.
- mode mapping: `644` reads as `160000`; `100664` as `100644`; `100755` stays.
- abbreviation length: counts 0, 1, 16383, 16384 give 7, 7, 7, 8.
- the `.git` name rules: each oracle name of `hash_object_checks_objects` (`.GiT`, `git~1`, `git~2`, `.git. .`,
  `.git::$INDEX_ALLOCATION`, `a\.git`, BOM plus `.git`, `.gi` U+200B `t`), and `GI7EBA~1`, `gitmod~5`, `MABA30~1`.
- atomic writes with the filesystem pseudo of S008: failure at each step leaves no final file and no temporary file.
- permissions table of B23 under umasks 022 and 077.
- the allocation limit: just under, at, and over.

Fuzzer seeds (`tests/fuzz`): loose files truncated at every byte; headers with every malformation of B12; trees with
random modes, names and orders; commits and tags with random header orders and identity lines.

## 9. Deliberately left out

- **Size disagreements accepted by the reference.** The reference streams a blob whose header size differs from its
  content and exits 0. We refuse (E01016, E01007): an object that disagrees with itself is corrupt. No in-scope test
  depends on the reference's behaviour.
- **Collision checks on existing loose files.** We do not compare a new object with an existing file of the same name
  (the reference does not either for loose objects).
- **Replace refs and grafts.** Dropped by the plan; lookups never redirect.
- **Partial clone and promisor objects.** Dropped; a missing object is missing.
- **The `fsck.skipList` file.** M3 (`fsck`), if kept.
- **Writing literal types with spaces read back.** Objects whose literal type contains a space can be written (B19)
  but cannot be read back even with `--allow-unknown-type`; the reference behaves the same.

## 10. Open questions

Closed:

- **Error-code coordination:** the register `specs/errors.md` holds every code; new codes are taken there first.
- **Checked reads** (user): reads stay as lax as the reference's: `cat-file` reads unchecked (B16).
- **Trailing bytes** (user): ignored on read, reported by `fsck` (B30).
- **`hash-object` outside a repository** (user): SHA-256 by default, switched by `--object-format` and
  `GIT_DEFAULT_HASH` (B3).

Still open:

1. **Abbreviation candidates' hint format** (B8) is our wording on standard error; the hint lines are skipped by the
   test map. Confirm the reference's order (kind then ID) is worth keeping. (Spec team, M2 revision syntax.)

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. This spec's blocks: E01010 to E01099 (E01032 to E01099
reserved) and E01100 to E01199 (E01158 to E01199 reserved for new findings); the findings' warning forms are
W01102 to W01157.

| Code | Summary |
|---|---|
| E01010 | A name resolves to no object |
| E01011 | An abbreviation matches several objects |
| E01012 | An object asked for by full ID is not in any store |
| E01013 | A loose object file is empty |
| E01014 | A loose object header is malformed |
| E01015 | An object's type is not one of the four kinds |
| E01016 | An object's content is shorter than its header says |
| E01017 | An object's content does not hash to its name |
| E01018 | Bytes follow a loose object's compressed stream |
| E01019 | Tag cycle while peeling |
| E01020 | An object is not of the kind needed |
| E01021 | A type name given by the user is not a kind |
| E01022 | An object is over the allocation limit |
| E01023 | `GIT_ALLOC_LIMIT` cannot be read |
| E01024 | No permission to add objects |
| E01025 | Writing a loose object failed |
| E01026 | Shared permissions could not be set |
| E01027 | Borrowed object directories nest too deep |
| E01028 | A borrowed object directory does not exist |
| E01029 | `fsck.<ID>` names no finding |
| E01030 | `fsck.<ID>` has an unknown severity |
| E01031 | A fatal finding cannot be lowered |
| E01100 to E01157 | The object-check findings, one each, in the order of 3.7 |
| W01102 to W01157 | The same findings reported as warnings (3.7) |
