# Spec: the mailmap

No code, no pseudocode, no identifiers from git's source.

Sources: black-box runs of the reference git 2.47.3 (the sessions below, with `check-mailmap` as the simplest
oracle); `dates-idents.md` for identities; `config.md` for the keys and the path type; `plumbing-objects.md` for
`cat-file --use-mailmap`.

## 1. Purpose and boundary

The mailmap maps the names and emails recorded in commits and tags to the canonical ones a project wants shown. It
covers:

- the `.mailmap` file format (also used by `mailmap.file`, `mailmap.blob` and `check-mailmap`'s options);
- where the mailmap is read from, in which order, and what wins;
- the matching rules: how a recorded name and email find their canonical ones;
- `check-mailmap`, which prints the canonical form of contacts given to it;
- what `cat-file --use-mailmap` rewrites (M1), and how `log` and `shortlog` use it (M4).

It stops at:

- how identities are made and cleaned when written (`dates-idents.md`); the mailmap only changes what is shown;
- the pretty-format placeholders and `log`/`shortlog` themselves (the history specs, M4); this spec says only which
  of them go through the mailmap;
- the object check that flags a `.mailmap` symbolic link in a tree (`objects.md` 3.7, `mailmapSymlink`).

## 2. Observable interface

### 2.1 Config keys and options

| Key or option | Meaning |
|---|---|
| `mailmap.file` | A path (config path type: `~` expanded) to a mailmap file, read after `.mailmap` and `mailmap.blob`. Relative to the top of the work tree. |
| `mailmap.blob` | An object name (any revision syntax, such as `HEAD:.mailmap`) of a blob holding a mailmap, read after `.mailmap`. In a bare repository it defaults to `HEAD:.mailmap`; an empty value turns that off. |
| `log.mailmap` | Boolean, default true: whether `log`, `show` and `whatchanged` show identities through the mailmap (M4). |
| `check-mailmap --mailmap-file=<file>` | One more file, read last. Relative to the current directory. |
| `check-mailmap --mailmap-blob=<blob>` | One more blob, read after the config sources and before `--mailmap-file`. |
| `cat-file --use-mailmap` / `--mailmap` | `plumbing-objects.md` B22. |
| `log --use-mailmap` / `--no-use-mailmap` / `--mailmap` | Override `log.mailmap` (M4). |

### 2.2 Sources, in the order they are read

1. `.mailmap` at the top of the work tree (none in a bare repository).
2. The blob `mailmap.blob` names (its default in a bare repository: `HEAD:.mailmap`).
3. The file `mailmap.file` names.
4. For `check-mailmap` only: `--mailmap-blob`, then `--mailmap-file`.

Every source is read; entries from later sources merge into, and win over, earlier ones (B3).

```text
$ cat .mailmap; cat ../mfile; git show HEAD:blobmm
One <a@x>
Two <a@x>
Three <a@x>
$ git check-mailmap 'Q <a@x>'                                               One <a@x>
$ git -c mailmap.file=../mfile check-mailmap 'Q <a@x>'                      Two <a@x>
$ git -c mailmap.blob=HEAD:blobmm check-mailmap 'Q <a@x>'                   Three <a@x>
$ git -c mailmap.blob=HEAD:blobmm -c mailmap.file=../mfile check-mailmap 'Q <a@x>'
Two <a@x>
$ git -c mailmap.file=../mfile check-mailmap --mailmap-file=../mf2 'Q <a@x>'   (mf2: Two <a@x>)
Two <a@x>
$ git -C bare.git check-mailmap 'Q <a@x>'                                   One <a@x>     (HEAD:.mailmap)
$ git -C bare.git -c mailmap.blob= check-mailmap 'Q <a@x>'                  Q <a@x>
```

### 2.3 `check-mailmap`

```text
check-mailmap [--stdin] [--mailmap-file=<file>] [--mailmap-blob=<blob>] <contact>...
```

- A contact is `Name <email>` or an email alone, with or without `<>`. Each argument is mapped and printed on its own
  line, in order; with `--stdin`, each line of standard input is a contact too, after the arguments.
- Output: `Name <email>` when the name is not empty, else `<email>`.
- No contact and no `--stdin`: E04252, exit 128. A repository is needed (`repository.md` E00100 outside one).

```text
$ printf 'N <n@x>\n' >.mailmap
$ git check-mailmap n@x '<n@x>' 'Q<n@x>' Q ''
N <n@x>
N <n@x>
N <n@x>
<Q>
<>
$ printf 'A <n@x>\nbad\n' | git check-mailmap --stdin
N <n@x>
<bad>
$ git check-mailmap
fatal: no contacts specified                                         exit 128
```

## 3. Formats

### 3.1 The mailmap file

```text
mailmap   = *( line ( LF / end ) )
line      = comment / entry / ignored
comment   = "#" *byte                                ; "#" as the very first byte only
entry     = name1 "<" email1 ">" [ name2 "<" email2 ">" ] rest
name1     = *byte-not-lt                             ; trimmed of spaces and tabs at both ends; may be empty
name2     = *byte-not-lt                             ; likewise
email1    = 1*byte-not-gt                            ; kept exactly, inner spaces included; must not be empty
email2    = *byte-not-gt                             ; kept exactly; may be empty
rest      = *byte                                    ; ignored: comments, CR, a third pair, anything
```

- A line whose first byte is `#` is a comment. A `#` anywhere else is ordinary text: `A # B <a@x>` names
  `A # B`, and `  # A <a@x>` names `# A`.
- A line with no `<`, or no `>` after it, or an empty first email, is ignored (`Bad line without email`,
  `New <> <a@x>`).
- After the first `>`, a second `<…>` makes a two-part entry; text between the two pairs is the old name. Text after a
  first `>` with no second pair is ignored, so `New <n@x> Old` is the one-part entry `New <n@x>`.
- Only the first two pairs count: `N <n@x> M <m@x> <o@x>` maps `M <m@x>` and ignores `<o@x>`.

### 3.2 What each entry means

| Line | Key (old) | New name | New email |
|---|---|---|---|
| `Proper Name <commit@email>` | email `commit@email`, any name | `Proper Name` | (unchanged) |
| `<proper@email> <commit@email>` | email `commit@email`, any name | (unchanged) | `proper@email` |
| `Proper Name <proper@email> <commit@email>` | email `commit@email`, any name | `Proper Name` | `proper@email` |
| `Proper Name <proper@email> Commit Name <commit@email>` | email `commit@email` with name `Commit Name` | `Proper Name` | `proper@email` |
| `<g@x>` alone | email `g@x`, any name | (unchanged) | (unchanged): no effect |

An empty name1 means "keep the name"; an empty name2 means "any name". In a one-part entry the email is both the key
and, unchanged, the new email.

## 4. Behaviour rules

### Reading

- **B1. Sources.** Given a command that uses the mailmap, when it first needs it, then the sources of 2.2 are read once,
  in order, and their entries merged (B3). Reading happens at most once per run.
- **B2. Missing and broken sources.** A `.mailmap` or `mailmap.file` that does not exist is skipped silently; so is a
  `mailmap.blob` (or `--mailmap-blob`) that names nothing. A `mailmap.blob` that names an object that is not a blob is
  E04250 (an error line; the command goes on without it). A `.mailmap` in the work tree that is a symbolic link is not
  followed: W02300 (`M2/patterns.md`'s warning for control files) names it, and the command goes on without it.
  Other open failures of a file are E04251.
  `mailmap.file` and `--mailmap-file` are followed through symbolic links.
- **B3. Merging.** Entries with the same key (the same email ignoring ASCII case, and the same old name ignoring ASCII
  case, or both without an old name) merge in reading order: a later entry's new name, if it has one, replaces the
  earlier's; its new email, if it has one, likewise. So `One <a@x>` then `Two <a@x>` gives `Two`; `<n@x> <a@x>` then
  `Other <a@x>` gives `Other <n@x>`. Entries with different keys never merge.

### Matching

- **B4. Lookup.** Given a recorded name and email, then the entries whose key email equals the email, ignoring case
  in ASCII letters only (`É` and `é` differ), are the candidates. Among them, an entry whose old name equals the name
  (trimmed, ignoring ASCII case) wins; else the entry without an old name; else there is no mapping. The order of the
  lines does not matter for this choice:

```text
$ printf 'Generic <a@x>\nSpecific <a@x> Who <a@x>\n' >.mailmap
$ git check-mailmap 'Who <a@x>' 'who <A@X>' 'Other <a@x>'
Specific <a@x>
Specific <a@x>
Generic <a@x>
```

- **B5. Applying.** Given the entry found, then the name is replaced if the entry has a new name, and the email if it
  has a new email; otherwise each stays as recorded, byte for byte (`c one <C@x>` with no match prints
  `c one <C@x>`).
- **B6. Emails are compared as written** apart from ASCII case: no trimming inside the brackets (`< a@x >` matches
  only ` a@x `), no other normalisation.
- **B7. Names come out as written in the mailmap,** inner spaces kept (`   E  Spaced   <e@x>` gives `E  Spaced`).
- **B8. Empty values.** A recorded empty email matches a key email that is empty (`New <n@x> <>` maps `Q <>`). A
  recorded empty name matches only entries without an old name (`<a@x>` against `New <n@x> <a@x>` gives
  `New <n@x>`; against only `New <n@x> Old <a@x>`, it stays `<a@x>`). The reference crashes in the second case
  (segmentation fault from `check-mailmap '<a@x>'`); we print the contact unmapped (section 9).

### Users

- **B9. `cat-file --use-mailmap`** (M1): rewrites the `author` and `committer` lines of commits and the `tagger` line
  of tags by B4 and B5, keeping the date and offset; `-s`, `%(objectsize)` and the batch sizes count the rewritten
  bytes (`plumbing-objects.md` B22):

```text
$ git cat-file -s HEAD; git cat-file --use-mailmap -s HEAD          (author Q <a@x>, mailmap One <a@x>)
164
168
```

- **B10. `log` and friends** (M4): with `log.mailmap` true (the default) or `--use-mailmap`, the `Author:`, `Commit:`
  and `Tagger:` lines of the built-in formats show mapped identities; the placeholders `%aN`, `%aE`, `%aL`, `%cN`,
  `%cE`, `%cL` always map, while `%an`, `%ae`, `%al`, `%cn`, `%ce`, `%cl` never do. `--no-use-mailmap` and
  `log.mailmap=false` turn the default off. `shortlog` always maps (its grouping and `-e` output use the canonical
  identity). Other users (`blame`, `for-each-ref`'s mailmap atoms) are their own specs' business (M4).

```text
$ git log -1 --format='%an|%aN|%ae|%aE|%cN'
Q|One|a@x|a@x|One
$ git log -1 | sed -n 2p; git -c log.mailmap=false log -1 | sed -n 2p
Author: One <a@x>
Author: Q <a@x>
```

- **B11. `check-mailmap`** (2.3): maps each contact by B4 and B5. A contact without `<` is an email alone (name
  empty); a contact `Name <email>` is split at the first `<`, the name trimmed, the email up to the following `>`.

## 5. Edge cases and hostile input

- **Huge mailmaps** (hundreds of thousands of lines): read once; lookups by email are not linear scans (an index by
  lower-cased email).
- **Lines with NUL bytes, invalid UTF-8, CR LF endings:** bytes kept as they are; a CR after the last `>` is part of the
  ignored rest.
- **Unbalanced brackets** (`N <a@x`, `>a<`): the line is ignored.
- **A `.mailmap` that is a directory or unreadable** (B2): E04251; **one that is a symbolic link**: W02300. The command
  goes on.
- **A hostile `.mailmap` in a cloned project** only changes what is displayed; nothing it says is run or written.
- **A `mailmap.blob` naming a tree or commit:** E04250, then the other sources.

## 6. Messages and exit codes

| Code | When | Message (our wording) | Exit | Reference says |
|---|---|---|---|---|
| E04250 | `mailmap.blob` names an object that is not a blob | `error[E04250]: mailmap.blob '<name>' is not a blob; ignoring it` | continues | `error: mailmap is not a blob: <name>` |
| E04251 | A mailmap file cannot be opened (a directory, no permission) | `error[E04251]: cannot read the mailmap <path>: <reason>; ignoring it` | continues | `error: unable to open mailmap at <path>: <reason>` (other reasons) |
| W02300 | A `.mailmap` in the work tree is a symbolic link (`M2/patterns.md`'s code) | `warning[W02300]: '<path>' not read: <reason>` | continues | `error: unable to open mailmap at <path>: Too many levels of symbolic links` (its map rule comes before E04251's) |
| E04252 | `check-mailmap` was given no contact | `error[E04252]: check-mailmap needs a contact, or --stdin` | 128 | `fatal: no contacts specified` |

Standard output of `check-mailmap`, `cat-file` and the history commands keeps the reference's form exactly.

## 7. Seams

None. The mailmap's parser and matcher are fixed by the reference's behaviour, so they are concrete. Its sources are
read through the object store (S009) for blobs and the file system for files.

## 8. Tests

Differential tests:

- `small_plumbing` (M1): its `check-mailmap` steps (an argument without brackets, `--stdin`, no contact).
- `cat_file_batches` (M1): `--use-mailmap` and `--mailmap` with `-p`, `-s`, `<type>`, `--batch` and `--batch-check`.
- From M4: the shortlog and log scenarios that set `.mailmap`, `mailmap.blob` and `mailmap.file`.

The reference's `t/` scripts: `t4203-mailmap` (M4 for its log and shortlog parts; its `check-mailmap` parts are M1),
`t1006-cat-file` (the mailmap steps).

Unit tests: the parser over every line of 3.1 and 3.2 and section 5; merging (B3) in both orders; lookup (B4) with
name-specific and generic entries in both orders, ASCII and non-ASCII case; the sessions above as a table.

Fuzzer seeds: random mailmap lines (brackets, `#`, spaces, tabs, CR) compared with the reference through
`check-mailmap`.

## 9. Deliberately left out

- **Case folding beyond ASCII:** as the reference, `É` and `é` are different.
- **The reference's crash** on a contact with an empty name and only a name-specific entry for its email (B8): we do
  not crash; differential tests do not use that case.

## 10. Open questions

1. **`check-mailmap` in M1.** The command is small and the M1 test `small_plumbing` calls it, so this spec puts it in
   M1. (Lead, to confirm.)

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. In the config area, beside dates and identities;
this spec's block is E04250 to E04299.

| Code | Summary |
|---|---|
| E04250 | `mailmap.blob` names an object that is not a blob |
| E04251 | A mailmap file cannot be opened |
| E04252 | `check-mailmap` was given no contact |
