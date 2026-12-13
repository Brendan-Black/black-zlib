# Spec: object plumbing (`hash-object`, `cat-file`, `mktree`, `mktag`, `commit-tree`, `var`)

No code, no pseudocode, no identifiers from git's source.

Sources: black-box runs of the reference git 2.47.3 (the sessions below, in a repository made by `git init -q repo`,
with `GIT_AUTHOR_NAME="[cut: name of git's]"`, `GIT_AUTHOR_EMAIL=[cut: name of git's]`, `GIT_COMMITTER_NAME="[cut: name of git's]"`,
`GIT_COMMITTER_EMAIL=[cut: name of git's]` and both dates `[cut: moment of git's] -0700`); `objects.md` for objects, findings and
the store; `cli.md` for option parsing and usage errors; `repository.md` for discovery.

## 1. Purpose and boundary

Six plumbing commands that scripts use to make and read objects. Their standard output and exit codes are machine-read
and match the reference exactly; their standard error is our own wording with codes.

| Command | Does | Needs a repository |
|---|---|---|
| `hash-object` | Computes an object's ID from a file or standard input; with `-w`, writes it. | Only with `-w` (and for `--path`/filters, M2) |
| `cat-file` | Shows an object's kind, size or content; batch modes read names from standard input. | Yes |
| `mktree` | Builds a tree from text lines in `ls-tree` form. | Yes |
| `mktag` | Checks a tag object's text and writes it. | Yes |
| `commit-tree` | Writes a commit of a tree, with parents and a message. | Yes |
| `var` | Prints logical variables (identities, editor, pager, paths). | No |

It stops at:

- revision syntax (`HEAD`, `v1`, `HEAD^{tree}`, `rev:path`) wherever a command takes an object name: the revision-syntax
  spec (M2). In M1 these commands accept full hex IDs and abbreviations (`objects.md` B5 to B8); the rest of the
  syntax plugs in when M2 lands, with no change to the rules below;
- content filters, attributes and textconv (`hash-object --path`, `cat-file --filters` and `--textconv`): M2 (S012).
  Marked **deferred (M2)** below;
- the mailmap (`cat-file --use-mailmap`): the file format and matching rules are `mailmap.md` (M1); this spec says
  what `cat-file` rewrites with it;
- signing (`commit-tree -S`): M5 (S025). Marked **deferred (M5)**.

An option marked deferred is refused until its milestone with `cli.md`'s E00026 ("not available yet in this
version"), exit 128, never as an unknown option (decided by the lead).
- packs: `--batch-all-objects` and `--unordered` work over loose objects in M1 and over packs once M3 lands;
- identities (names, emails, dates): `dates-idents.md`; this spec says only which commands use them strictly.

## 2. Observable interface

Option parsing, abbreviations of long options, `--no-` forms, `-h` (usage on standard output, exit 129) and usage
errors (exit 129) follow `cli.md`. The usage text is our own.

### 2.1 `hash-object`

```text
hash-object [-t <type>] [-w] [--path=<file> | --no-filters] [--stdin [--literally]] [--] <file>...
hash-object [-t <type>] [-w] --stdin-paths [--no-filters]
```

| Option | Meaning |
|---|---|
| `-t <type>` | The kind to hash as (`blob` by default). With `--literally`, any text. |
| `-w` | Also write the object into the repository. |
| `--stdin` | Hash standard input first (before any files). Counted: given twice is a usage error. |
| `--stdin-paths` | Read file names from standard input, one a line, and hash each. |
| `--literally` | Skip the object check, and allow any type name (`objects.md` B19). |
| `--no-filters` | Hash the bytes as they are. |
| `--filters` | Undo `--no-filters`. |
| `--path=<file>` | Apply the filters that `<file>` would get. **Deferred (M2).** |
| `--object-format=<format>` | Ours (the reference has no such option): the format to hash in outside a repository (B5). |
| `--` | Ends options. |

Output: one full hex ID and LF per object, in input order (standard input first, then files in order).

### 2.2 `cat-file`

```text
cat-file <type> <object>
cat-file (-e | -p) <object>
cat-file (-t | -s) [--allow-unknown-type] <object>
cat-file (--textconv | --filters) [<rev>:<path> | --path=<path> <rev>]
cat-file (--batch | --batch-check | --batch-command)[=<format>] [--batch-all-objects] [--buffer]
         [--follow-symlinks] [--unordered] [--textconv | --filters] [-Z]
```

| Option | Meaning |
|---|---|
| `<type> <object>` | Print the content of `<object>` peeled to `<type>` (B16). |
| `-e` | Exit 0 if the object exists, 1 if not; print nothing. |
| `-p` | Print the content, trees in readable form (3.3). |
| `-t` | Print the kind. |
| `-s` | Print the size in bytes. |
| `--allow-unknown-type` | With `-t` or `-s`, accept objects of a literal type. |
| `--use-mailmap`, `--mailmap` (and `--no-` forms) | Rewrite identities through the mailmap (B22, `mailmap.md`). |
| `--batch[=<format>]` | For each name on standard input, a record with the content (3.2). |
| `--batch-check[=<format>]` | For each name, a record without content. |
| `--batch-command[=<format>]` | Read commands from standard input (B19). |
| `--batch-all-objects` | Batch every object in every store instead of reading standard input. |
| `--buffer` | Do not flush output after each record (B20). |
| `--follow-symlinks` | In batch modes, follow symbolic links inside trees for `<tree-ish>:<path>` names (B21). Needs M2's revision syntax. |
| `--unordered` | With `--batch-all-objects`, any order (store order). |
| `-Z` | Batch input and output records end with NUL instead of LF. |
| `-z` | Batch input records end with NUL; output still uses LF. |
| `--textconv` | Show a blob through its textconv driver. **Deferred (M2).** |
| `--filters` | Show a blob as checkout would write it. **Deferred (M2).** |
| `--path=<path>` | The path for `--textconv`/`--filters` when the name has none. **Deferred (M2).** |

### 2.3 `mktree`

```text
mktree [-z] [--missing] [--batch]
```

| Option | Meaning |
|---|---|
| `-z` | Input lines end with NUL; names are not unquoted. |
| `--missing` | Allow entries whose objects are not in the repository. |
| `--batch` | Build several trees: an empty line ends each tree. |

Input: lines in `ls-tree` form (3.4) on standard input. Output: each tree's ID and LF.

### 2.4 `mktag`

```text
mktag [--[no-]strict]
```

Input: a tag object's text on standard input. Output: its ID and LF. `--strict` is the default. Arguments after the
options are ignored.

### 2.5 `commit-tree`

```text
commit-tree <tree> [(-p <parent>)...]
commit-tree [(-p <parent>)...] [-S[<keyid>]] [(-m <message>)...] [(-F <file>)...] <tree>
```

| Option | Meaning |
|---|---|
| `-p <parent>` | A parent commit; repeatable, order kept. |
| `-m <message>` | A message paragraph; repeatable. |
| `-F <file>` | Message text from a file (`-` for standard input); repeatable. |
| `-S[<keyid>]`, `--gpg-sign[=<keyid>]`, `--no-gpg-sign` | Sign the commit. **Deferred (M5).** |

Output: the new commit's ID and LF.

### 2.6 `var`

```text
var (-l | <variable>)
```

| Variable | Value |
|---|---|
| `GIT_COMMITTER_IDENT` | The committer identity line (3.5 of `objects.md`), strict (B33). |
| `GIT_AUTHOR_IDENT` | The author identity line, strict. |
| `GIT_EDITOR` | The editor command (B37). |
| `GIT_SEQUENCE_EDITOR` | The editor for rebase todo lists (B37). |
| `GIT_PAGER` | The pager command (B38). |
| `GIT_DEFAULT_BRANCH` | The branch name `init` would use (`repository.md`). |
| `GIT_SHELL_PATH` | The shell used for commands given as one string: `/bin/sh`. |
| `GIT_ATTR_SYSTEM` | The system attributes file, `/etc/gitattributes`; no value when `GIT_ATTR_NOSYSTEM` is true. |
| `GIT_ATTR_GLOBAL` | `core.attributesFile` (with `~/` expanded), else `$XDG_CONFIG_HOME/git/attributes`, else `$HOME/.config/git/attributes`; no value if none can be formed. |
| `GIT_CONFIG_SYSTEM` | `GIT_CONFIG_SYSTEM` if set, else `/etc/gitconfig`; no value when `GIT_CONFIG_NOSYSTEM` is true. |
| `GIT_CONFIG_GLOBAL` | `GIT_CONFIG_GLOBAL` if set (one value); else two values, one a line: the XDG file (`$XDG_CONFIG_HOME/git/config`, else `$HOME/.config/git/config`) and `$HOME/.gitconfig`, each only if it can be formed. |

### 2.7 Environment and config read

| Name | Used by |
|---|---|
| `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL`, `GIT_AUTHOR_DATE`, `GIT_COMMITTER_NAME`, `GIT_COMMITTER_EMAIL`, `GIT_COMMITTER_DATE`, `EMAIL` | Identity (`dates-idents.md`; B33, B34). |
| `author.name`, `author.email`, `committer.name`, `committer.email`, `user.name`, `user.email`, `user.useConfigOnly` | Identity. |
| `i18n.commitEncoding` | `commit-tree` (B30, B31). |
| `core.quotePath` | Quoting of names in `cat-file -p` of trees (3.1). |
| `GIT_EDITOR`, `core.editor`, `VISUAL`, `EDITOR`, `TERM`, `GIT_SEQUENCE_EDITOR`, `sequence.editor` | `var` (B37). |
| `GIT_PAGER`, `core.pager`, `PAGER` | `var` (B38). |
| `fsck.<finding>` | `mktag` (B27). |
| `core.disambiguate` | Abbreviations (`objects.md` B8). |

## 3. Formats

### 3.1 C-style quoting

**Output.** A name is printed as is unless it contains a byte below 0x20, the byte 0x7F, `"` or `\`, or (when
`core.quotePath` is true, the default) a byte 0x80 or above. Then it is printed between double quotes, with BEL, BS,
TAB, LF, VT, FF, CR, `"` and `\` written as `\a`, `\b`, `\t`, `\n`, `\v`, `\f`, `\r`, `\"`, `\\`, other bytes that
need quoting written as `\` and three octal digits, and every other byte as is. With `core.quotePath` false, bytes
0x80 and above are printed as is (but a name still gets quotes if it needs them for another byte).

```text
$ git cat-file -p <tree>
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	"a\a"
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	"a\"b"
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	"caf\303\251"
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	"f\177"
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	"h\033"
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	sp ace
$ git -c core.quotePath=false cat-file -p <tree>
...
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	café
```

**Input** (`hash-object --stdin-paths`, `mktree` without `-z`, `info/alternates`): a line that starts with `"` is
unquoted: the escapes above, `\` and three octal digits (the first 0 to 3), up to the closing `"`; text after the
closing quote is ignored. Any other escape, or no closing quote, is E01203. A line not starting with `"` is taken
literally.

### 3.2 `cat-file` batch records

A batch format is text with placeholders:

| Placeholder | Value |
|---|---|
| `%(objectname)` | The full hex ID. |
| `%(objecttype)` | The kind (`blob`, `tree`, `commit`, `tag`). |
| `%(objectsize)` | The size in bytes (after mailmap rewriting, B22). |
| `%(objectsize:disk)` | The bytes the object takes in its store: a loose file's size. |
| `%(deltabase)` | The delta base's ID; the null ID for loose objects (M3 for packs). |
| `%(rest)` | The rest of the input line after the name (B18). |
| `%%`, and any `%` not followed by `(` | Themselves (`%x` stays `%x`). |

The default format is `%(objectname) %(objecttype) %(objectsize)`. An empty format (`--batch-check=`) is allowed and
gives an empty line. An unknown placeholder is E01204; a `%(` without `)` is E01205; both exit 128 before reading
any input.

Records (`<T>` is LF, or NUL with `-Z`):

```text
found, --batch-check / info:      <format line><T>
found, --batch / contents:        <format line><T><content><T>
not found:                        <name> missing<T>
ambiguous abbreviation:           <name> ambiguous<T>
--follow-symlinks, link outside:  symlink <len><T><target><T>
--follow-symlinks, dangling:      dangling <len><T><name><T>
--follow-symlinks, loop:          loop <len><T><name><T>
--follow-symlinks, not a dir:     notdir <len><T><name><T>
```

`<name>` is the name as read (after B18's splitting). `<len>` is the byte length of the line that follows. Content is
the raw content of any kind (trees in their binary form, not as `-p` shows them).

```text
$ printf 'ce013625030ba8dba906f756967f9e9ca394464a\nnope\nce01 extra words\n\n9979\n' | git cat-file --batch
ce013625030ba8dba906f756967f9e9ca394464a blob 6
hello

nope missing
ce01 extra words missing
 missing
9979 ambiguous
$ printf 'ce01 extra words\nce01\n' | git cat-file --batch-check='%(objectname) %(objectsize:disk) %(deltabase) [%(rest)] %(objecttype)'
ce013625030ba8dba906f756967f9e9ca394464a 21 0000000000000000000000000000000000000000 [extra words] blob
ce013625030ba8dba906f756967f9e9ca394464a 21 0000000000000000000000000000000000000000 [] blob
$ printf 'info HEAD\0contents HEAD:f\0' | git cat-file --batch-command -Z | od -c
... b l o b   5 \0 f i l e \n \0
```

(The `ce01` disk size, 21, is the reference's loose file at compression level 1; our compressor may give another size.
Tests mask `%(objectsize:disk)` for loose objects.)

### 3.3 `cat-file -p` of a tree

One line per entry, in stored order:

```text
<mode, six octal digits> SP <kind> SP <full hex ID> TAB <name, quoted by 3.1> LF
```

The mode is the canonical one (`objects.md` 3.3, so a stored `40000` shows as `040000`, a stored `100664` as
`100644`, a stored `644` as `160000`); the kind follows from it (`tree` for 040000, `commit` for 160000, `blob`
otherwise), not from the named object.

```text
$ git cat-file -p HEAD^{tree}
040000 tree 73be9459cdeee59bb09bfde7bbc8132d8810fb41	d
100644 blob ce013625030ba8dba906f756967f9e9ca394464a	f
```

Other kinds are printed raw by `-p`: blobs, commits and tags byte for byte.

### 3.4 `mktree` input lines

```text
line   = mode SP type SP hex-id TAB name
mode   = octal number          ; leading zeros allowed; any value
type   = "blob" / "tree" / "commit"
hex-id = full hex ID of the repository's format
name   = rest of the line      ; unquoted by 3.1 if it starts with `"` (not with -z)
```

Lines end with LF (CR is part of the name), or NUL with `-z`. `ls-tree`'s long form (with a size column) is not
accepted.

### 3.5 `var -l`

First every config entry visible to the command, as `<key>=<value>` lines in the order the config is read (the config
spec's listing; a key with no value is printed as `<key>` alone), then one `<VARIABLE>=<value>` line for each variable
of 2.6 that has a value, in the table's order. A variable with two values gives two lines. A value with newlines is
printed as is (it is not split).

```text
$ git var -l
<config entries>
GIT_COMMITTER_IDENT=[cut: name of git's] <[cut: name of git's]> [cut: moment of git's] -0700
GIT_AUTHOR_IDENT=[cut: name of git's] <[cut: name of git's]> [cut: moment of git's] -0700
GIT_EDITOR=vi
GIT_SEQUENCE_EDITOR=vi
GIT_PAGER=less
GIT_DEFAULT_BRANCH=main
GIT_SHELL_PATH=/bin/sh
GIT_ATTR_SYSTEM=/etc/gitattributes
GIT_ATTR_GLOBAL=/home/u/.config/git/attributes
GIT_CONFIG_SYSTEM=/etc/gitconfig
GIT_CONFIG_GLOBAL=/home/u/.config/git/config
GIT_CONFIG_GLOBAL=/home/u/.gitconfig
```

(`GIT_DEFAULT_BRANCH` is `main`, our built-in default when `init.defaultBranch` is not set (`repository.md` B26,
decided by the user); the reference prints `master`. Tests that compare it set `init.defaultBranch` explicitly, or run
with the test variable of `repository.md` B26 on our side. The editor and pager fallbacks are build-time choices at
the reference; see B37, B38.)

## 4. Behaviour rules

### `hash-object`

- **B1. Sources.** Given `--stdin`, then standard input is read whole and hashed first; then each `<file>` in order.
  Given `--stdin-paths`, then standard input is read line by line (LF ends a line; a CR before it is dropped; lines
  starting with `"` are unquoted by 3.1, else E01203 at the first bad line after the earlier IDs were printed), and each
  line is a file to hash; its ID is printed and flushed before the next line is read, so a caller can feed names one at
  a time. With neither and no files, nothing happens, exit 0.
- **B2. Files.** Given a file name, then the file is opened (following symbolic links) and its bytes hashed, streaming
  (`objects.md` B34). Relative names are relative to the current directory. A file that cannot be opened is
  `M2/pathspec.md`'s E02357 (naming it and the system's reason; the reference words it as for any file that cannot be
  opened), exit 128, after printing the IDs of the files before it. A name that is not a regular file once opened (a
  directory) is E01202.
- **B3. Kind.** Given `-t <type>` without `--literally`, then `<type>` must be a kind (exact, lower case), else E01021
  (exit 128) before anything is read. With `--literally`, any text is the literal type name (`objects.md` B19),
  including the empty text.
- **B4. Checks.** Given kind tree, commit or tag and no `--literally`, then the content gets the object check of
  `objects.md` 3.7, strict (warn raised to error), with every reported finding counting, info ones included, and
  `fsck.*` config not read. Each finding is printed as an error line with its code; for commits and tags the check
  stops at the first; for trees all tree findings are reported (`objects.md` B36). Then E01200, exit 128, nothing
  written, nothing printed for this object. The deferred `.gitmodules` and `.gitattributes` checks (`objects.md` B38)
  then run inside a repository and print their findings as error lines, but do not stop the command (the ID is printed
  and the object written, exit 0); outside a repository they are skipped. Blobs are not checked.
- **B5. Writing.** Given `-w`, then a repository is required (`repository.md`, E00100 if none) and each object is
  written (`objects.md` B18 to B26) before its ID is printed. Without `-w`, nothing is written and no repository is
  needed. The format is the repository's when there is one (`GIT_DEFAULT_HASH` is then ignored, and an
  `--object-format` naming the other format is E01228, exit 128); outside a repository it is `--object-format`, else
  `GIT_DEFAULT_HASH`, else SHA-256 (`objects.md` B3, decided by the user). The reference always hashes in SHA-1 outside
  a repository; the differential harness sets `GIT_DEFAULT_HASH=sha1` on our side in SHA-1 mode, so its comparisons
  line up, and tests of the default itself are expected differences.
- **B6. Filters.** Given a repository, `-w` or not, and no `--no-filters`, then a blob read from a file is converted as
  `add` would convert it (end-of-line and clean filters, by its path or by `--path`). **Deferred (M2):** in M1 the bytes
  are hashed as they are, as with `--no-filters`. Standard input (`--stdin`) is never filtered unless `--path` is given.
- **B7. Usage.** `--stdin` with `--stdin-paths`, files with `--stdin-paths`, `--path` with `--no-filters`, and
  `--stdin` given twice are usage errors (`cli.md` E00006, as section 6 lists), exit 129, as at the reference, which
  prints its usage after them.

```text
$ git hash-object hello empty
ce013625030ba8dba906f756967f9e9ca394464a
e69de29bb2d1d6434b8b29ae775ad8c2e48c5391
$ printf 'first\n' | git hash-object --stdin hello
9c59e24b8393179a5d712de4f990178df5734d99
ce013625030ba8dba906f756967f9e9ca394464a
$ printf '"a"\nb\r\n"\\141"\n"a\n' | git hash-object --stdin-paths     (in repo, a=a\n, b=bbbb\n)
78981922613b2afb6025042ff6bd878ac1994e85
b43365601deda38ead8e75a666ffdbd3773ea1bd
78981922613b2afb6025042ff6bd878ac1994e85
fatal: line is badly quoted                                             exit 128
$ git hash-object -w hello                                              (outside a repository)
fatal: not a git repository (or any parent up to mount point /)        exit 128
$ printf '100644 b\0<id>100644 a\0<id>' | git hash-object -t tree --stdin
error: object fails fsck: treeNotSorted: not properly sorted
fatal: refusing to create malformed object                              exit 128
$ (tree with a .gitmodules entry whose blob is missing) | git hash-object -t tree --stdin
error: object fails fsck: gitmodulesMissing: unable to read .gitmodules blob
f0a3523991137b58557a12d7c1f1a557a0946696                                exit 0
$ printf 'hi\n' | git hash-object -w --stdin --literally -t bogus
097ca4930d4b1ebaeecad514f3434d7a1dbd5f78
```

The reference crashes (signal) on a tree naming `.gitmodules` hashed outside a repository; we skip the deferred check
there (B4) and print the ID, exit 0.

### `cat-file`

- **B8. One object.** Given exactly one mode among `-e`, `-p`, `-t`, `-s`, `<type>`, `--textconv`, `--filters`, and
  exactly one object name (two words for `<type> <object>`), then the name is resolved (`objects.md` B5 to B8; M2 adds
  the revision syntax). A name that resolves to nothing is E01010 (with E01011 first for an ambiguous abbreviation),
  exit 128, in every mode, `-e` included.
- **B9. `-e`.** Given a resolved ID, then exit 0 if the object exists (the store can read its header), else exit 1,
  printing nothing. A full hex ID that is not in any store gives exit 1, not an error.
- **B10. `-t` and `-s`.** Given an ID, then the kind or the decimal size and LF, from the header only (`objects.md`
  B11): a loose object damaged after its header still answers. A missing object is E01012, exit 128. A literal type is
  E01015, exit 128, unless `--allow-unknown-type` is given: then `-t` prints the literal type name and `-s` the size.
  With `--use-mailmap` and a commit or tag, `-s` gives the size after rewriting (B22).
- **B11. `-p`.** Given an ID, then trees are printed by 3.3, and blobs, commits and tags raw. A missing or unreadable
  object is E01010 for the name (the reference's wording here is "not a valid object name"), exit 128; damage met while
  streaming is the codec's code, exit 128, after whatever was already printed. A literal type is E01015.
- **B12. Unchecked reads.** Every `cat-file` read is unchecked (`objects.md` B16): an object whose file holds other
  content shows that content.
- **B13. `--allow-unknown-type`.** Given it with any mode but `-t` or `-s`, then E01213, exit 128.
- **B14. Batch output form.** Given a batch mode, then each record is written by 3.2; names come from standard input
  (or from the stores with `--batch-all-objects`); no name argument is allowed (E00007). Missing and ambiguous names
  give their records and the batch goes on (exit 0). Damage that makes an object unreadable before its header is known
  (`objects.md` section 5) prints the store's error line and then the `missing` record. A literal
  type ends the batch with E01015, exit 128. Damage met while writing content ends the batch, exit 128, after the
  record's first line.
- **B15. Input lines.** Given `--batch`/`--batch-check` input, then a record ends at LF (with a CR before it dropped)
  or at NUL with `-z`/`-Z`. An empty line is the empty name, giving the record that is a space and `missing`.
- **B16. `<type> <object>`.** Given a kind and a name, then the object is peeled to that kind (`objects.md` B17: tags
  to what they name, commits to their tree when a tree is wanted; never a tree to a commit, never anything to a blob
  but a tag) and its raw content printed. Not reachable: E01020, exit 128. A type that is not a kind is E01021, exit
  128, before the name is resolved. A tag cycle is E01019.
- **B17. `--batch-all-objects`.** Given it, then every object in every store is batched once, sorted by ID, unless
  `--unordered` asks for store order (loose objects in directory order; in M3, packs in pack order first). Standard
  input is not read. An object of a literal type ends the batch with E01015, exit 128, before anything is printed (the
  objects are listed before output starts).
- **B18. `%(rest)`.** Given a format that uses `%(rest)` (in `--batch`/`--batch-check`), then each input line is split
  at its first space or tab: the name is before it, and `%(rest)` is what follows after skipping spaces and tabs (the
  end is kept as is). Without `%(rest)` in the format, the whole line is the name (so `HEAD ` with a trailing space is
  the name `HEAD `, missing). In `--batch-command` the argument is never split, and `%(rest)` is empty.
- **B19. `--batch-command`.** Given it, then each input record is a command:
  - `contents <name>`: the `--batch` record for `<name>`;
  - `info <name>`: the `--batch-check` record;
  - `flush`: write out queued records; allowed only with `--buffer` (else E01211, exit 128).
  A command is matched by its name at the start of the record: then `contents` and `info` need a space and an
  argument (`info` alone, or `infox HEAD`, is E01208), `flush` must stand alone (E01209). An empty record is E01206; a
  record starting with white space is E01207; anything else is E01210. Each of these ends the run with exit 128: records
  already written stay written, and records queued by `--buffer` are dropped (B20). The format, if given, applies to
  both commands.
- **B20. Buffering.** Given no `--buffer`, then output is flushed after every record, so a caller can read each answer
  before sending the next name. Given `--buffer`, output is flushed only at the end; with `--batch-command` the
  commands are queued and run at `flush` or at the end of input; queued commands are dropped if the run dies.
- **B21. `--follow-symlinks`.** Given a name of the form `<tree-ish>:<path>` (M2) in a batch mode, then symbolic links
  met while walking `<path>` inside the tree are followed: a link's target is taken relative to the link's directory;
  a link to a directory continues the walk inside it. The result:
  - inside the tree: the found object's record;
  - the target leaves the tree (absolute, or above the root): the `symlink` record with the target as a path from the
    root (`../outside` for `d/up` → `../../outside`), or the absolute target as written;
  - the final target does not exist: `dangling` with the original name;
  - more than 40 links in one walk: `loop` with the original name;
  - a path component that is not a directory: `notdir` with the original name;
  - names without `:` are looked up as usual; `HEAD:` is the root tree.
  Given `--follow-symlinks` outside a batch mode, E00006, exit 129.
- **B22. Mailmap.** Given `--use-mailmap` (or `--mailmap`), then in commits the `author` and
  `committer` lines, and in tags the `tagger` line, have their name and email replaced by the mailmap's canonical ones
  (`mailmap.md` B1 to B9; the mailmap is read once per run, from the sources of `mailmap.md` 2.2)
  (other headers, the message and the date untouched); the rewritten bytes are what `-p`, `<type>`, `--batch` print
  and what `-s`, `%(objectsize)` count. `-t` is unaffected. `--no-mailmap` turns it off again.
- **B23. Filters and textconv.** **Deferred (M2)**; until then `--filters`, `--textconv` and `--path` are refused with
  E00026, exit 128, as is `hash-object --path`. Given `--filters` or `--textconv` with `<rev>:<path>` (or `<rev>`
  and `--path=<path>`), then a blob is shown as checkout would write it at that path, or through that path's textconv
  driver (none: as is). A name without a path and no `--path` is E01212, exit 128. In batch modes, every blob needs a
  path from its name (E01212, exit 128, after the record's first line); other kinds are printed as usual.
- **B24. Usage errors** (exit 129 unless noted; codes from `cli.md`): no mode and not two arguments; a mode without
  its object (E00007); too many arguments (E00007); two modes (`-t -s`: E00006); more than one batch option (E00006);
  a single-object mode with a batch mode (E00006); `--buffer`, `--follow-symlinks`, `-Z`, `-z` or
  `--batch-all-objects` without a batch mode (E00006); `--batch-all-objects` with `-p` (E00006); `--path` without
  `--filters`/`--textconv` (E00006); `--textconv` without a name (E00007). `--unordered` alone is accepted and does
  nothing.

```text
$ git cat-file -t ce013625030ba8dba906f756967f9e9ca394464a; git cat-file -s ce01362; git cat-file -p ce0136
blob
6
hello
$ git cat-file -e 1234567890123456789012345678901234567890; echo $?
1
$ git cat-file -t 1234567890123456789012345678901234567890
fatal: git cat-file: could not get object info                         exit 128
$ git cat-file -e nonsense
fatal: Not a valid object name nonsense                                 exit 128
$ git cat-file tree ce01
fatal: git cat-file ce01: bad file                                      exit 128
$ git cat-file -t 9979
error: short object ID 9979 is ambiguous
hint: The candidates are:
hint:   9979c49 blob
hint:   9979e06 blob
fatal: Not a valid object name 9979                                     exit 128
$ git cat-file -t 4b825dc642cb6eb9a060e54bf8d69288fbee4904             (not stored: the empty tree)
tree
$ git cat-file --allow-unknown-type -t 097ca49; git cat-file --allow-unknown-type -s 097ca49
bogus
3
$ git cat-file -t 097ca49
fatal: invalid object type                                              exit 128
$ printf 'info HEAD\nflush\n' | git cat-file --batch-command
acfe53755bc0f33a308f9f9a19f0ba28af7c1dd4 commit 169
fatal: flush is only for --buffer mode                                  exit 128
$ printf 'HEAD:lf\nHEAD:dang\nHEAD:abs\nHEAD:d/up\nHEAD:l1\nHEAD:nd\nHEAD:ld/g\n' | git cat-file --batch-check --follow-symlinks
f73f3093ff865c514c6c51f867e35f693487d0d3 blob 5
dangling 9
HEAD:dang
symlink 11
/etc/passwd
symlink 10
../outside
loop 7
HEAD:l1
notdir 7
HEAD:nd
5746a69ce6c4d26bbd2964d109e752b07951bc4a blob 5
```

### `mktree`

- **B25. Building.** Given input lines (3.4), then each is parsed; a line that does not match is E01214 naming it,
  exit 128. The type word must be `blob`, `tree` or `commit` (else E01021), and must equal the kind the mode implies:
  `tree` for a directory mode (file-type bits 040000), `commit` for a gitlink mode (160000), `blob` for any other
  number (else E01217). Unless `--missing` or a gitlink, the object must exist (else E01218, naming the entry and ID);
  if it exists its kind must equal the type word (else E01219), with or without `--missing`. A name containing `/` is
  E01216. Duplicate names are not detected; names are not checked otherwise (empty, `.`, `.git` all pass).
- The entries are sorted by `objects.md` 3.3 and written as a tree whose modes are the given numbers in octal without
  leading zeros (`0100644` is written `100644`; `644` stays `644`; `100666` stays `100666`). The ID is printed.
- **B26. Batches.** Given `--batch`, then an empty line ends a tree: the tree so far is written and printed (an empty
  line with no entries before it writes the empty tree), and building starts again. At the end of input, the last tree
  is written if it has entries; if it has none, nothing more is printed (so empty input prints nothing). Without
  `--batch`, an empty line is E01215, and the one tree is written at the end of input (empty input gives the empty
  tree).

```text
$ printf '' | git mktree
4b825dc642cb6eb9a060e54bf8d69288fbee4904
$ git mktree --batch </dev/null                                         (no output)
$ printf '100644 blob 4b825dc642cb6eb9a060e54bf8d69288fbee4904\tx\n' | git mktree
fatal: entry 'x' object 4b825dc642cb6eb9a060e54bf8d69288fbee4904 is a tree but specified type was (blob)
$ printf '100644 blob 1234567890123456789012345678901234567890\tm\n' | git mktree
fatal: entry 'm' object 1234567890123456789012345678901234567890 is unavailable
$ printf '100644 blob 1234567890123456789012345678901234567890\tm\n' | git mktree --missing
8603686e510ae873121dbc4476b48b9c01cebf44
$ printf '100644 tree <blob id>\tx\n' | git mktree
fatal: entry 'x' object type (tree) doesn't match mode type (blob)
$ printf '100644 blob <id> 5\tc\n' | git mktree
fatal: input format error: 100644 blob <id> 5	c
$ printf '100644 blob <id>\ta/b\n' | git mktree
fatal: path a/b contains slash
$ printf '100644 blob <id>\tb\n\n100644 blob <id>\tc\n' | git mktree --batch
f09792be40f18f537c28b624b7bc7771f25082e1
435927d2fe872add393f6b83553075ffeb232cba
```

### `mktag`

- **B27. Making a tag.** Given standard input, then it is read whole and checked as a tag (`objects.md` 3.7): strict
  by default; `extraHeaderEntry` is raised to warn first (so it is checked); then `fsck.<finding>` config applies
  (`objects.md` B39). With `--strict` every reported finding is an error; with `--no-strict` findings at warn or info
  are printed as warnings and the tag is accepted, while error and fatal findings still fail. Each finding is printed
  with its code; the check stops at the first failing finding; then E01220, exit 128.
- Then the tagged object is read, checked (`objects.md` B16): missing is E01012 (exit 128); a kind other than the
  `type` line's is E01221 (exit 128); a hash mismatch is E01017 followed by E01222 (exit 128).
- Then the input bytes, unchanged, are written as a tag and its ID printed. A NUL in the message, or no message, is
  accepted.

```text
$ printf 'object 4b825dc642cb6eb9a060e54bf8d69288fbee4904\ntype tree\ntag t\ntagger T <t@t> 978307200 +0000\n\nmessage\n' | git mktag
16f53e0ac3ee899fa1d90a7a1fbad137317a6899
$ printf 'object 4b82…\ntype tree\ntag bad..name\n\n' | git mktag
error: tag input does not pass fsck: badTagName: invalid 'tag' name: bad..name
fatal: tag on stdin did not pass our strict fsck check                  exit 128
$ printf 'object 4b82…\ntype tree\ntag bad..name\n\n' | git mktag --no-strict
warning: tag input does not pass fsck: badTagName: invalid 'tag' name: bad..name
warning: tag input does not pass fsck: missingTaggerEntry: invalid format - expected 'tagger' line
eafa0f77ccfbb2823dbed2e66d207238cf9cfe12
$ printf 'object 4b82…\ntype blob\ntag t\ntagger T <t@t> 978307200 +0000\n\nm\n' | git mktag
fatal: object '4b825dc642cb6eb9a060e54bf8d69288fbee4904' tagged as 'blob', but is a 'tree' type
$ printf 'object 4b82…\ntype tree\ntag t\ntagger T <t@t> x +0000\n\nm\n' | git mktag --no-strict
error: tag input does not pass fsck: badDate: invalid author/committer line - bad date
fatal: tag on stdin did not pass our strict fsck check                  exit 128
$ printf '…tag a..b…' | git -c fsck.badTagName=ignore mktag
9aea4242deace4e397636af07107a4d0781950aa
```

### `commit-tree`

- **B28. Arguments.** Given the options in order: `-p <parent>` resolves the name preferring commits (`objects.md` B8)
  and the object must be a commit, no peeling (a tag is E01020; a name resolving to nothing E01010); a parent already
  given is dropped with an E01224 error line (the command goes on). `-m <text>`: if the message so far is not empty, add
  LF; add the text; then add LF unless the message now ends with one or is still empty. `-F <file>` (`-` is standard
  input): if the message so far is not empty, add LF; add the file's bytes as they are (no LF added). A file that cannot
  be read is E01201, exit 128.
- **B29. The tree and the message.** Then exactly one argument must remain (else E01223, exit 128): the tree, resolved
  preferring trees and required to be a tree, no peeling (a commit or tag is E01020). If the message is still empty
  (no `-m`/`-F`, or only empty ones), it is read whole from standard input. A NUL anywhere in the message is E01227,
  exit 1, nothing written.
- **B30. The commit.** Then the commit is written: `tree`, the `parent` lines in order, `author` (B33, strict), then
  `committer` (strict), then `encoding <name>` when `i18n.commitEncoding` is set to something other than `utf-8` or
  `utf8` (any case), an empty line, and the message as built (not cleaned up, no LF added).
- **B31. UTF-8.** When the encoding is UTF-8 (unset counts), then the whole commit text (headers and message) is
  checked for UTF-8: each byte that does not start a valid sequence is replaced by the two-byte UTF-8 form of that byte
  read as Latin-1, and a warning W01225 is printed (once) after the commit is written. Valid means: sequences of 2 to 4
  bytes with correct continuation bytes, the shortest form, at most U+10FFFF, not a surrogate (U+D800 to U+DFFF), not
  U+FDD0 to U+FDEF, and not a code point ending in FFFE or FFFF.
- **B32. Output.** The ID and LF, exit 0. With **deferred (M5)** `-S`, the commit is signed (`objects.md` 3.4); until
  M5, `-S` and `--gpg-sign` are refused with E00026 ("not available yet in this version"), exit 128, before anything
  is written, and `--no-gpg-sign` is accepted and does nothing.

```text
$ git commit-tree $T -m a -m b -m 'trail

'                                      → message bytes: a \n \n b \n \n t r a i l \n \n
$ git commit-tree $T -m first -F msg -m last     (msg = "from a file\nno newline")
                                       → message bytes: first \n \n from a file \n no newline \n last \n
$ printf 'x\n' | git commit-tree $T -m ''        → message "x\n" (empty -m reads standard input)
$ git commit-tree $T -p $O -p $O -m dup
error: duplicate parent 76a57ce2bf33b96e5824acab4b2827d4cddce759 ignored
0c61b1dee4ef64a87c892d5ffab43d0cde203e68                                exit 0
$ git commit-tree $T -p v1 -m x
fatal: b67cd1c61faabf8abd9cf6814d0ee41c8978eb2b is not a valid 'commit' object
$ git commit-tree $T extra -m x
fatal: must give exactly one tree                                       exit 128
$ printf 'a\0b\n' | git commit-tree $T
error: a NUL byte in commit log message not allowed.                    exit 1
$ printf 'caf\xe9\n' | git commit-tree $T
Warning: commit message did not conform to UTF-8.
You may want to amend it after fixing the message, or set the config
variable i18n.commitEncoding to the encoding your project uses.
312447fd3f3ec494ce90ce0c0800b0473a43aa69                                (message stored as "café", UTF-8)
$ printf 'caf\xe9\n' | git -c i18n.commitEncoding=ISO-8859-1 commit-tree $T
a003a68426fc5839fb736de01f21587fdc481c65                                (header "encoding ISO-8859-1", bytes kept)
```

### Identity

Identities follow `dates-idents.md` (B20 to B29 there). This spec only says which use each command makes:

- **B33. Strict and lax uses.** `commit-tree` (author and committer) and `var GIT_AUTHOR_IDENT` / `GIT_COMMITTER_IDENT`
  are strict uses (`dates-idents.md` B26): a refusal is fatal, exit 128, with its E04057 to E04062 code, and nothing is
  written or printed. `var -l` uses the lax rules (`dates-idents.md` B27): it never refuses an identity, an empty name
  becomes the login name, and a badly guessed email is printed as it is. A date in `GIT_AUTHOR_DATE` or
  `GIT_COMMITTER_DATE` that cannot be read is fatal (E04053) in both.
- **B34. Order in `commit-tree`.** The author is built before the committer, so with both broken only the author's
  refusal is printed.

```text
$ GIT_AUTHOR_DATE='[cut: moment of git's]' git commit-tree $T -m x   → author [cut: name of git's] <[cut: name of git's]> 1112904793 +0200
$ GIT_AUTHOR_EMAIL= git var GIT_AUTHOR_IDENT
[cut: name of git's] <> [cut: moment of git's] -0700
$ GIT_AUTHOR_NAME= git commit-tree $T -m x
fatal: empty ident name (for <[cut: name of git's]>) not allowed          exit 128
$ GIT_COMMITTER_NAME= git var -l | grep IDENT
GIT_COMMITTER_IDENT=<login> <[cut: name of git's]> [cut: moment of git's] -0700
GIT_AUTHOR_IDENT=[cut: name of git's] <[cut: name of git's]> [cut: moment of git's] -0700
```

### `var`

- **B35. One variable.** Given one name from 2.6, then its value(s) and LF each, exit 0; if it has no value (for
  example `GIT_CONFIG_SYSTEM` under `GIT_CONFIG_NOSYSTEM`, `GIT_EDITOR` on a dumb terminal with nothing set), nothing,
  exit 1. Any other name, no argument, more than one argument, or `-l` with a name, is a usage error (E00007), exit 129.
- **B36. `-l`.** Given `-l`, then 3.5, exit 0, with lenient identities (B33). Works without `HOME`.
- **B37. Editor.** `GIT_EDITOR`, else `core.editor`, else `VISUAL` unless the terminal is dumb (`TERM` unset or `dumb`),
  else `EDITOR`, else `vi` unless the terminal is dumb, else no value. `GIT_SEQUENCE_EDITOR`: `GIT_SEQUENCE_EDITOR`,
  else `sequence.editor`, else the editor. (The reference's own fallback is a build-time choice; the one used for the
  oracle printed `editor`. Tests must set an editor.)
- **B38. Pager.** `GIT_PAGER`, else `core.pager`, else `PAGER`, else `less`; an empty value means `cat`. (A build-time
  fallback at the reference, as for the editor; the oracle printed `pager`.)
- **B39. `GIT_DEFAULT_BRANCH`.** The name `init` would choose (`repository.md` B26). An invalid `init.defaultBranch` is
  that spec's E00300, exit 128.

```text
$ git var NOT_A_VARIABLE                                                exit 129 (usage)
$ GIT_CONFIG_NOSYSTEM=1 git var GIT_CONFIG_SYSTEM                       exit 1, no output
$ HOME=/t XDG_CONFIG_HOME=/t/foo git var GIT_CONFIG_GLOBAL
/t/foo/git/config
/t/.gitconfig
$ GIT_CONFIG_GLOBAL=/x/y git var GIT_CONFIG_GLOBAL
/x/y
$ git -c core.attributesFile='~/attrs' var GIT_ATTR_GLOBAL
/home/u/attrs
$ GIT_PAGER= PAGER= git var GIT_PAGER
cat
$ git -c init.defaultBranch='bad..name' var GIT_DEFAULT_BRANCH
fatal: invalid branch name: init.defaultBranch = bad..name              exit 128
```

## 5. Edge cases and hostile input

- **`hash-object` on a symbolic link:** the target's bytes are hashed (the link is followed); `add` differs (it hashes
  the link text), which is M2's business.
- **`hash-object` on a directory:** E01202, exit 128.
- **`hash-object --stdin-paths` with CRLF lines:** the CR is dropped; quoted lines are unquoted; a bad quote stops the
  run after the earlier IDs (B1).
- **Huge input:** `hash-object` streams files (`objects.md` B34) and is not subject to the allocation limit; standard
  input is read whole (subject to it when it is a pipe).
- **`hash-object -t tree` of hostile trees:** every finding of `objects.md` 3.7 (the differential test's 50 trees, 34
  commits, 15 tags). Hashing never panics on malformed input; the parser stops at the first unparseable byte.
- **`cat-file` on damaged loose objects:** `objects.md` section 5. In batch modes, damage before the header gives a
  `missing` record and the batch goes on; damage after the header ends the batch after the record's first line.
- **`cat-file` tag cycles:** `cat-file commit t2` where `t2`'s file names itself ends with E01019, exit 128 (the
  reference loops forever).
- **`cat-file --batch` with a name containing spaces:** without `%(rest)` the name is the whole line.
- **`cat-file --batch-command` with stray input:** each malformed record ends the run with its code, exit 128, after
  the records before it.
- **`--follow-symlinks` loops:** a cycle of two links ends as `loop` after 40 links, never more.
- **`mktree` with CRLF input:** the CR stays in the name (only LF ends a line), as at the reference.
- **`mktree` with duplicates or `.git`:** written as given; `fsck` finds them later.
- **`mktree` with a mode of `0` or a huge octal number:** accepted as a number (blob unless the file-type bits say
  otherwise); written in octal.
- **`mktag` with no input:** `unterminatedHeader` (E01101), then E01220.
- **`commit-tree` with a message file that is a directory or unreadable:** E01201.
- **Identities with control characters:** cleaned (`dates-idents.md` B25); never break the line format.
- **Standard output closed or full:** `cli.md` E00024, exit 128.

## 6. Messages and exit codes

Our wording. Codes from `objects.md` (E01010 to E01031, findings E01100 to E01157), `dates-idents.md` (E04053 to
E04062) and `cli.md` (E00001 to E00007, E00024) are used as the rules above say. The last column guides
`tests/support/messages.map`.

| Code | When | Message (our wording) | Exit | Reference says |
|---|---|---|---|---|
| E01200 | `hash-object` refused a malformed object | `error[E01200]: not writing <kind> from <source>: it fails the object check (findings above)` | 128 | `fatal: refusing to create malformed object` |
| E01201 | An input file cannot be read | `error[E01201]: cannot read <file>: <reason>` | 128 | `fatal: git commit-tree: failed to read '<file>': <reason>` (`fatal: could not open '<file>' for reading: <reason>`, `hash-object`'s, is E02357) |
| E01202 | A path cannot be hashed | `error[E01202]: cannot hash <path>: it is not a file` | 128 | `fatal: Unable to hash <path>` |
| E01203 | A quoted input line is malformed | `error[E01203]: badly quoted line: <line>` | 128 | `fatal: line is badly quoted`; `fatal: invalid quoting` |
| E01204 | A batch format has an unknown placeholder | `error[E01204]: unknown placeholder %(<name>) in the batch format` | 128 | `fatal: bad cat-file format: %(<name>)` |
| E01205 | A batch format has an unclosed placeholder | `error[E01205]: the batch format's %(<text> is not closed by ')'` | 128 | `fatal: bad cat-file format: element '<text>' does not end in ')'` |
| E01206 | An empty batch command | `error[E01206]: empty command (record <n>)` | 128 | `fatal: empty command in input`; `fatal: unknown command: ''` (with `-Z`) |
| E01207 | White space before a batch command | `error[E01207]: the command '<record>' starts with white space` | 128 | `fatal: whitespace before command: '<record>'` |
| E01208 | A batch command without its argument | `error[E01208]: '<command>' needs an object name` | 128 | `fatal: <command> requires arguments` |
| E01209 | A batch command given an argument it does not take | `error[E01209]: '<command>' takes no argument` | 128 | `fatal: <command> takes no arguments` |
| E01210 | An unknown batch command | `error[E01210]: unknown command '<record>' (contents, info or flush)` | 128 | `fatal: unknown command: '<record>'` |
| E01211 | `flush` without `--buffer` | `error[E01211]: flush needs --buffer` | 128 | `fatal: flush is only for --buffer mode` |
| E01212 | Filters or textconv without a path | `error[E01212]: '<name>' has no path; give <rev>:<path> or --path` | 128 | `fatal: <object>:<path> required, only <object> '<name>' given`; `fatal: missing path for '<id>'` |
| E01213 | `--allow-unknown-type` outside `-t`/`-s` | `error[E01213]: --allow-unknown-type works only with -t or -s` | 128 | `fatal: git cat-file --allow-unknown-type: use with -s or -t` |
| E01214 | A `mktree` line is malformed | `error[E01214]: line <n> is not '<mode> <type> <id><TAB><name>': <line>` | 128 | `fatal: input format error: <line>` |
| E01215 | An empty `mktree` line without `--batch` | `error[E01215]: empty line <n>: empty lines separate trees only with --batch` | 128 | `fatal: input format error: (blank line only valid in batch mode)` |
| E01216 | A `mktree` name with a slash | `error[E01216]: entry name '<name>' contains '/'` | 128 | `fatal: path <name> contains slash` |
| E01217 | A `mktree` type that disagrees with the mode | `error[E01217]: entry '<name>': mode <mode> means a <kind>, not a <type>` | 128 | `fatal: entry '<name>' object type (<type>) doesn't match mode type (<kind>)` |
| E01218 | A `mktree` entry's object is missing | `error[E01218]: entry '<name>': object <id> is not in this repository (use --missing to allow)` | 128 | `fatal: entry '<name>' object <id> is unavailable` |
| E01219 | A `mktree` entry's object is of another kind | `error[E01219]: entry '<name>': object <id> is a <kind>, not a <type>` | 128 | `fatal: entry '<name>' object <id> is a <kind> but specified type was (<type>)` |
| E01220 | `mktag` refused the tag text | `error[E01220]: not writing the tag: it fails the tag check (findings above)` | 128 | `fatal: tag on stdin did not pass our strict fsck check` |
| E01221 | The tagged object is of another kind | `error[E01221]: the tag says <id> is a <type>, but it is a <kind>` | 128 | `fatal: object '<id>' tagged as '<type>', but is a '<kind>' type` |
| E01222 | The tagged object fails its hash check | `error[E01222]: not writing the tag: the object it names is corrupt` | 128 | `fatal: tag on stdin did not refer to a valid object` |
| E01223 | `commit-tree` without exactly one tree | `error[E01223]: commit-tree takes exactly one tree, got <n> arguments` | 128 | `fatal: must give exactly one tree` |
| E01224 | A parent given twice | `error[E01224]: parent <id> given twice; using it once` | continues | `error: duplicate parent <id> ignored` |
| W01225 | A commit's text was not UTF-8 | `warning[W01225]: the commit text was not valid UTF-8; bytes were read as Latin-1 (set i18n.commitEncoding if that is wrong)` | (none) | `Warning: commit message did not conform to UTF-8.` and two more lines (skip) |
| E01226 | Standard input could not be read | `error[E01226]: cannot read standard input: <reason>` | 128 | `fatal: could not read from stdin: <reason>`; `fatal: git commit-tree: failed to read: <reason>` |
| E01227 | A NUL in a commit message | `error[E01227]: the commit message contains a NUL byte` | 1 | `error: a NUL byte in commit log message not allowed.` |
| E01228 | `hash-object --object-format` disagrees with the repository | `error[E01228]: this repository uses <format>; --object-format=<other> applies only outside a repository` | 128 | (no such option at the reference) |

The identity hint before E04057 to E04061 is `dates-idents.md`'s (the reference's "Author identity unknown" block:
skip).

Object-check findings are printed one a line, before E01200 or E01220, as
`error[E011nn]: <ID>: <our description>` (strict) or `warning[W011nn]: <ID>: <our description>` (`mktag --no-strict`),
the same number in both forms (`objects.md` 3.7).
The reference's lines are `error: object fails fsck: <ID>: <text>` (`hash-object`) and
`error: tag input does not pass fsck: <ID>: <text>` or `warning: tag input does not pass fsck: <ID>: <text>`
(`mktag`).

Usage errors (`cli.md`; exit 129 for every row, E00006 included: the reference treats these conflicts as usage
errors, unlike the commands where `cli.md` gives E00006 exit 128):

| Situation | Code | Reference says |
|---|---|---|
| Unknown or ambiguous option, missing value | E00001, E00002, E00003 | (`cli.md`) |
| `hash-object --stdin --stdin-paths`, `--stdin-paths` with files, `--path` with `--no-filters`, `--stdin` twice | E00006 | `error: Can't use --stdin-paths with --stdin`; `error: Can't specify files with --stdin-paths`; `error: Can't use --path with --no-filters`; `error: Multiple --stdin arguments are not supported` |
| `cat-file` mode without its object, too many arguments, `<type>` mode with other than two words, batch with an argument, `var` with a wrong name or count | E00007 | `fatal: <object> required with '-t'`; `fatal: too many arguments`; `fatal: only two arguments allowed in <type> <object> mode, not <n>`; `fatal: batch modes take no arguments`; `fatal: <rev> required with '--textconv'` |
| `cat-file` options that exclude each other | E00006 | `error: options '-s' and '-t' cannot be used together`; `error: only one batch option may be specified`; `fatal: '-p' is incompatible with batch mode`; `fatal: '--buffer' requires a batch mode` (and the same for `--follow-symlinks`, `-Z`, `-z`, `--batch-all-objects`); `fatal: '--path=<path\|tree-ish>' needs '--filters' or '--textconv'` |

## 7. Seams

- **S009 Object store**: every read and write (`objects.md` section 7); `cat-file` uses info, read (unchecked) and
  stream; `--batch-all-objects` uses enumerate; `mktag` uses a checked read.
- **S002 Object hash**, **S001 Compression codec**, through the store.
- **S003 Clock** and the strict date reader: through `dates-idents.md`, for identities.
- **S006 Terminal**: whether the terminal is dumb, for `var GIT_EDITOR` (through `TERM`).
- **S012 Content filters** (M2): `hash-object` filters, `cat-file --filters`/`--textconv`.
- **S025 Signing** (M5): `commit-tree -S`.

## 8. Tests

Differential tests (in `tests/differential.rs`, ignored until M1):

- `hash_object`: sources, options, usage errors, `--stdin-paths` quoting and
  per-line answers (the open2 step), `--literally`, `core.compression=0`, a SHA-256 repository;
- `cat_file`: every single-object mode, abbreviations and ambiguity, usage errors, batch records, `%(rest)`,
  `--buffer`;
- `cat_file_reads_what_git_wrote`: every kind, `-p` of trees, `<type>` peeling, `--batch` of every kind;
- `hash_object_checks_objects`: every finding through `hash-object -t`, writing, `--literally`, outside a repository,
  SHA-256;
- `commit_tree`: messages, parents, wrong kinds, encodings, identity environment and config;
- `small_plumbing`: the `var`, `mktree` and `mktag` steps (its other steps are other specs');
- `cat_file_batches`: `--batch-command`, `--buffer`, `-z`, `-Z`, `--follow-symlinks` (needs M2's `rev:path`), mailmap
  (`mailmap.md`), format errors, option conflicts;
- `objects_of_the_wrong_type`: objects written with `--literally` (its other steps are M2 to M4);
- `hostile::tags_that_tag_themselves_end`: `cat-file -t t3^{}` and `cat-file commit t2` end (B16);
- `hostile::objects_that_are_not_what_they_are_named` and `hostile::big_blobs_fit_under_the_allocation_limit`: the
  `cat-file` steps.

The reference's `t/` scripts (from `tools/parity/scope.txt`): `t1006-cat-file`, `t1007-hash-object`, `t1010-mktree`,
`t1100-commit-tree-options`, `t3800-mktag`, `t0007-git-var`, `t8007-cat-file-textconv` (M2), `t8010-cat-file-filters`
(M2), `t1050-large`, `t1060-object-corruption`, `t1517-outside-repo`, `t3900-i18n-commit` (the `commit-tree` encoding
parts).

Unit tests: C-quoting both ways (every escape, octal, trailing text); the batch format parser (every placeholder, `%%`,
`%x`, unclosed); `%(rest)` splitting with spaces and tabs; batch-command parsing (each error of B19); `mktree` mode to
type mapping and octal writing; `commit-tree` message assembly (each oracle case above); the UTF-8 fix-up (each class
of invalid sequence); identity cleaning (crud at both ends, `<`, `>`, LF inside).

Fuzzer seeds: `cat-file --batch-command` record streams; `mktree` line streams; `mktag` texts; identity strings.

## 9. Deliberately left out

- **`cat-file --batch-all-objects` over packs, `%(objectsize:disk)` and `%(deltabase)` of packed objects:** M3.
- **`hash-object` writing big files to a pack** (over `core.bigFileThreshold`): M3; in M1 they are written loose.
- **The reference's crash** on `hash-object -t tree` with `.gitmodules` outside a repository: we print the ID.
- **The reference's endless loop** on `cat-file` of a self-tagging tag: we stop with E01019.
- **The build-time editor and pager fallbacks** of the reference (`editor`, `pager` in the oracle's build): ours are
  `vi` and `less`.

## 10. Open questions

None. Closed:

1. **`commit-tree -S` before M5** (lead): the general code E00026, "not available yet in this version" (B32); the
   same for every deferred option (section 1).
2. **Mailmap in M1** (lead): `mailmap.md` is an M1 spec; `--use-mailmap` is no longer deferred (B22).
3. **`var -l` is a lax use:** `dates-idents.md` B26 and B27 now say so.
4. **`GIT_DEFAULT_BRANCH`** (user): `main` when `init.defaultBranch` is not set (3.5).
5. **Usage-error exit codes:** probed; `cli.md` B29 now gives E00006 the reference's exit per command: 129 for
   `cat-file` and `hash-object`, 128 elsewhere unless a command's spec says otherwise.
6. **`hash-object` outside a repository** (user): SHA-256 by default (B5).

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. Reserved for this spec's future codes: E01229 to
E01299.

| Code | Summary |
|---|---|
| E01200 | `hash-object` refused a malformed object |
| E01201 | An input file cannot be read |
| E01202 | A path cannot be hashed (not a file) |
| E01203 | A quoted input line is malformed |
| E01204 | A batch format has an unknown placeholder |
| E01205 | A batch format has an unclosed placeholder |
| E01206 | An empty batch command |
| E01207 | White space before a batch command |
| E01208 | A batch command without its argument |
| E01209 | A batch command given an argument it does not take |
| E01210 | An unknown batch command |
| E01211 | `flush` without `--buffer` |
| E01212 | Filters or textconv without a path |
| E01213 | `--allow-unknown-type` outside `-t` and `-s` |
| E01214 | A `mktree` line is malformed |
| E01215 | An empty `mktree` line without `--batch` |
| E01216 | A `mktree` name contains a slash |
| E01217 | A `mktree` type disagrees with its mode |
| E01218 | A `mktree` entry's object is missing |
| E01219 | A `mktree` entry's object is of another kind |
| E01220 | `mktag` refused the tag text |
| E01221 | The tagged object is of another kind |
| E01222 | The tagged object fails its hash check |
| E01223 | `commit-tree` without exactly one tree |
| E01224 | A parent given twice (continues) |
| W01225 | Warning: a commit's text was not UTF-8 |
| E01226 | Standard input could not be read |
| E01227 | A NUL byte in a commit message |
| E01228 | `hash-object --object-format` disagrees with the repository |
