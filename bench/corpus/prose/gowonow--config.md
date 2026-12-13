# Spec: configuration

No code, no pseudocode, no identifiers from git's source.

Sources: black-box runs of the reference git 2.47.3 (oracle sessions below), RFC 3986 for the URL rules of section
3.6, ECMA-48 for the colour escapes of section 3.5.

## 1. Purpose and boundary

This module reads and writes configuration: the files, the command-line and environment settings, includes, typed
values, URL-scoped keys, and the `git config` command. It covers:

- the syntax of a configuration file, and what a reader makes of each line;
- where configuration comes from, in which order, and how a key with several values resolves;
- includes, plain and conditional;
- the typed readings of a value (boolean, integer, path, expiry date, colour) used by every other module;
- choosing the value of `<section>.<url>.<key>` for a URL;
- editing a file in place without disturbing what it does not change;
- the `git config` command in both its option form and its subcommand form.

It stops at:

- what any particular key means (each module that reads a key owns it);
- finding the repository and naming its directory: the discovery spec. This spec only says which file in the
  repository directory holds its configuration;
- running the editor for `git config --edit` (seam S005, and the editor rules of M5) and deciding whether standard
  output is a terminal (seam S006);
- reading loose dates for `expiry-date` values: the dates spec (`dates-idents.md`) and seam S010;
- `git var`, aliases and other commands that read configuration: their own specs. They use this module's lookups.

## 2. Observable interface

### 2.1 Sources and their order

Configuration is the concatenation of the sources below, read in this order. A later setting of a key overrides an
earlier one for single-valued lookups; multi-valued lookups see every setting in this order.

| # | Scope name | Source | Read when |
|---|---|---|---|
| 1 | `system` | the file named by `GIT_CONFIG_SYSTEM`, else the system file, `/etc/gitconfig` (as in the reference build; decided by the lead) | unless `GIT_CONFIG_NOSYSTEM` is true |
| 2 | `global` | `$XDG_CONFIG_HOME/git/config` (or `$HOME/.config/git/config` when `XDG_CONFIG_HOME` is unset or empty), then `$HOME/.gitconfig`; or instead only the file named by `GIT_CONFIG_GLOBAL` | always; missing files are skipped |
| 3 | `local` | `config` in the repository's common directory | inside a repository |
| 4 | `worktree` | `config.worktree` in the current worktree's own directory (the repository directory for the main worktree) | inside a repository whose config sets `extensions.worktreeConfig` to true |
| 5 | `command` | `GIT_CONFIG_COUNT` settings, then `GIT_CONFIG_PARAMETERS` settings (which include those of `-c` and `--config-env`) | always |

Rules for the file sources:

- A file that does not exist, or a path one of whose directories is not a directory, is skipped silently.
- A file that exists but cannot be read for lack of permission is skipped silently when it is one of the standard
  files of rows 1 to 4. (A file reached through an include is not: see B23.)
- A path that is a directory gives a warning naming it (W04025) and is skipped.
- `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_SYSTEM` replace the default files completely; an empty value names a file
  called "" which does not exist. `/dev/null` is the usual way to read nothing.
- `GIT_CONFIG_NOSYSTEM` is read as a boolean (section 3.5.1); an empty value is false; a value that is not a boolean
  is fatal (E04049, exit 128).
- With `HOME` unset there is no global file for reading; commands that must name the global file (`config --global`)
  die with E04050. With `HOME` set but empty, the paths are `/.gitconfig` and `/.config/git/config`.

```text
$ git config --show-origin --show-scope --get-all s.v      # both global files exist
global	file:/home/u/.config/git/config	xdg
global	file:/home/u/.gitconfig	home
$ GIT_CONFIG_GLOBAL=/tmp/gg git config --show-origin --get-all s.v ; echo $?
1
$ GIT_CONFIG_SYSTEM=/tmp/gg GIT_CONFIG_NOSYSTEM=bogus git config -l
fatal: bad boolean environment value 'bogus' for 'GIT_CONFIG_NOSYSTEM'
```

### 2.2 Settings from the command line and the environment

- **`git -c <key>=<value>`**: split at the first `=`. `-c <key>` with no `=` sets the key with no value (the
  implicit true of section 3.1); `-c <key>=` sets it to the empty string. The key is checked only when configuration is
  first read (B30), not while the options are parsed.
- **`git --config-env=<key>=<variable>`** (also `--config-env <key>=<variable>`): split at the last `=`; the value is
  the named environment variable's. These are checked at once, while the options are parsed, even for commands that
  read no configuration: no `=` (E04011), an empty variable name (E04011), an unset variable (E04012). The key itself is
  checked later, like `-c`'s.
- **`GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>`, `GIT_CONFIG_VALUE_<n>`** for n from 0 to count minus 1. The count is
  decimal, may have leading white space and a leading `+`, and must have nothing after its digits. An empty count is
  zero. A count that is not a number is E04007; a negative or huge one is E04008. A missing `KEY_<n>` is E04009, a
  missing `VALUE_<n>` is E04010 (an empty value is allowed and is the empty string).
- **`GIT_CONFIG_PARAMETERS`**: the command-line settings handed down to child processes (format in section 3.4).
  When git starts with `-c` or `--config-env`, it appends each such setting to this variable, in order, so that every
  child sees them. `GIT_CONFIG_COUNT` and its variables are left as they are.
- **`GIT_CONFIG`**: read only by `git config` (section 2.4), as if it were `--file`.

```text
$ GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=t.v GIT_CONFIG_VALUE_0=count \
  GIT_CONFIG_PARAMETERS="'t.v'='params'" \
  git -c t.v=dashc --config-env=t.v=HOME config --show-origin --show-scope --get-all t.v
command	command line:	count
command	command line:	params
command	command line:	dashc
command	command line:	/home/u
$ git -c alias.p='!env | grep GIT_CONFIG' -c 'T.V=a b' -c t.w --config-env=Sec.Sub.Key=HOME p
GIT_CONFIG_PARAMETERS='alias.p'=''\!'env | grep GIT_CONFIG' 'T.V'='a b' 't.w'= 'Sec.Sub.Key'='/home/u'
```

The key is written into `GIT_CONFIG_PARAMETERS` as given; it is put in canonical form (section 3.2) only when read.

### 2.3 Files the module names

| File | Meaning |
|---|---|
| `<repository>/config` | the repository's settings (scope `local`) |
| `<worktree directory>/config.worktree` | per-worktree settings (scope `worktree`) |
| `<file>.lock` | the lock taken while a file is rewritten (B40) |

How the repository directory is named in messages and in `--show-origin` (`.git/config` from anywhere in the work
tree, `config` from inside the repository directory, `repo/.git/config` with `GIT_DIR=repo/.git`, an absolute path
when the directory was found by walking up from inside it) is the discovery spec's. This module uses the name it is
given, and builds an included file's name from it (B21).

### 2.4 The `git config` command

The command has an option form (an action flag) and a subcommand form. A subcommand is recognised only as the first
argument after `config`; `git config -f f get x` is the option form with key `get`. Option parsing stops at the first
argument that is not an option: everything after it is a positional argument, so `git config --get-regexp ^a
--fixed-value x` has three positional arguments.

**Subcommands** (exit 129 on a wrong argument count, E04045):

| Subcommand | Arguments | Options of its own |
|---|---|---|
| `list` | none | display options, type options, `--includes` |
| `get` | `<name>` | `--all`, `--regexp`, `--value=<pattern>`, `--fixed-value`, `--url=<url>`, `--default=<value>`, display, type, `--includes` |
| `set` | `<name> <value>` | `--all`, `--value=<pattern>`, `--fixed-value`, `--append`, `--comment=<text>`, type |
| `unset` | `<name>` | `--all`, `--value=<pattern>`, `--fixed-value` |
| `rename-section` | `<old> <new>` | none |
| `remove-section` | `<name>` | none |
| `edit` | none | none |

Every subcommand takes the file options. Each subcommand's `-h` lists only its own options and exits 129. An option
not listed for a subcommand is an unknown option (usage, 129).

**Option-form actions** (at most one; two actions together is a usage error, 129):

| Action | Positional arguments | Equivalent |
|---|---|---|
| (none) with 1 or 2 arguments | `<name> [<value-pattern>]` | `--get` |
| (none) with 2 or 3 arguments | `<name> <value> [<value-pattern>]` | set, replacing values that match the pattern |
| (none) with 0 or more than 3 | | E04045 "no action", 129 |
| `--get` | `<name> [<value-pattern>]` | `get` |
| `--get-all` | `<name> [<value-pattern>]` | `get --all` |
| `--get-regexp` | `<name-regex> [<value-pattern>]` | `get --all --regexp --show-names` |
| `--get-urlmatch` | `<section>[.<key>] <url>` | `get --url=<url>` (B37) |
| `--add` | `<name> <value>` | `set --append` |
| `--replace-all` | `<name> <value> [<value-pattern>]` | `set --all` |
| `--unset` | `<name> [<value-pattern>]` | `unset` |
| `--unset-all` | `<name> [<value-pattern>]` | `unset --all` |
| `--rename-section` | `<old> <new>` | `rename-section` |
| `--remove-section` | `<name>` | `remove-section` |
| `-l`, `--list` | none | `list` |
| `-e`, `--edit` | none | `edit` |
| `--get-color` | `<name> [<default>]` | (B38) |
| `--get-colorbool` | `<name> [<stdout-is-tty>]` | (B39) |

**File options** (at most one, else E04038, 129): `--system`, `--global`, `--local`, `--worktree`, `-f`/`--file
<file>` (`-` is standard input), `--blob <blob>`. `GIT_CONFIG` set in the environment counts as `--file` and conflicts
with any other file option. Without a file option, reads see all sources (2.1) and writes go to the `local` file.

**Display options:** `-z`/`--null`, `--name-only`, `--show-origin`, `--show-scope`, `--show-names`.

**Type options:** `-t`/`--type <type>` with `bool`, `int`, `bool-or-int`, `bool-or-str`, `path`, `expiry-date`,
`color`; the shorthands `--bool`, `--int`, `--bool-or-int`, `--bool-or-str`, `--path`, `--expiry-date`; `--no-type`
clears the type. Giving the same type twice is fine; two different types is E04044 (129); an unknown type name is
E04043 (128). `--list` ignores the type.

**Other options:** `--default <value>`, `--comment <text>`, `--fixed-value`, `--includes`/`--no-includes`.

Checks between options (usage errors, 129, E04041, unless stated):

| Option | Allowed with |
|---|---|
| `--comment` | setting actions only |
| `--show-origin` | `--get`, `--get-all`, `--get-regexp`, `--list`, and the `get` and `list` subcommands (also `get --url`) |
| `--name-only` | `--list`, `--get-regexp` and the subcommands `list` and `get` |
| `--default` | `--get` and `get` without `--all` or `--url` (with those, `get` dies with E04042, exit 128) |
| `--fixed-value` | actions that take a value pattern, and only when one is given |
| `--url` (on `get`) | not with `--all`, `--regexp` or `--value` (E04042, exit 128) |

`--show-scope` is accepted with every reading action, `--get-urlmatch` included.

**Includes default:** includes are followed (B20) when no file option is given; with a file option they are followed
only with `--includes`. `--no-includes` turns them off.

**Exit codes of `git config`** (machine-readable; they match the reference):

| Code | When |
|---|---|
| 0 | success; also a failed editor run in `edit` (an error is printed, the exit is still 0) |
| 1 | reading: the key has no value (none found); an invalid key on reading; `--get-colorbool` answering "no" without a tty argument |
| 2 | writing: the key has no section or no variable name |
| 3 | writing: the file is not a valid config file (for example it is a directory) |
| 4 | writing: the new file could not be written or put in place |
| 5 | unsetting a key that is not set; setting or unsetting one value of a key that has several |
| 6 | an invalid value pattern or key pattern |
| 128 | fatal errors: unreadable explicit file, malformed line, bad typed value, failed include, and the like |
| 129 | usage errors |
| 255 | the lock could not be taken; an invalid new section name; a line too long to rewrite (B44) |

### 2.5 Output of the reading actions

All output goes to standard output. Each item ends with a newline, or with NUL under `-z`.

| Action | One item, no `-z` | One item with `-z` |
|---|---|---|
| `--get`, `--get-all`, `get` | `<value>` | `<value>` NUL |
| `--get-regexp`, `get --show-names`, `--get-urlmatch` with a section only | `<name> <value>` | `<name>` LF `<value>` NUL |
| `--list` | `<name>=<value>` | `<name>` LF `<value>` NUL |
| `--name-only` with list or regexp | `<name>` | `<name>` NUL |

- A key set with no value (implicit true): `--get` prints an empty line; `--list` prints `<name>` with no `=`;
  `--get-regexp` prints `<name>` with no space; with `-z` it is `<name>` NUL. A typed reading prints the typed form.
- `--show-scope` puts `<scope>` and a tab (or NUL under `-z`) before each item; `--show-origin` puts `<origin>` and a
  tab (or NUL) before each item, after the scope.
- Origins: `file:<path>` (the path as named; under `-z` raw, otherwise quoted in C style when it contains a double
  quote, a backslash, a control character or a byte of 128 or more), `blob:<blob name as given>`, `standard input:`,
  `command line:`. Settings from `-f`, `--blob` and standard input have scope `command`.
- A file given to `-f` or by `GIT_CONFIG` as a relative path is named relative to the top of the work tree when the
  command runs inside one (`-f c` run in `repo/sub` shows `file:sub/c`).
- Names are printed in canonical form (section 3.2).
- `get --show-names` with a full key and `--url` prints only the value (as the reference does); with a section only
  it prints names.

```text
$ printf '[a]\n\tb = 1\n\tt\n' >'we"ird	f'
$ git config -f 'we"ird	f' --show-origin --show-scope -l
command	file:"we\"ird\tf"	a.b=1
command	file:"we\"ird\tf"	a.t
$ git config -f 'we"ird	f' --show-origin --show-scope -z -l | od -c | head -2
0000000   c   o   m   m   a   n   d  \0   f   i   l   e   :   w   e   "
0000020   i   r   d  \t   f  \0   a   .   b  \n   1  \0   c   o   m   m
$ git config -f 'we"ird	f' a.t | od -c
0000000  \n
```

## 3. Formats

### 3.1 File syntax

A file is a sequence of bytes. Its grammar, after the two transformations below, is:

```text
file          = [bom] *( blank / comment / header / entry / LF )
bom           = %xEF.BB.BF                      ; only at the very start
blank         = 1*ws
comment       = ( "#" / ";" ) *( any byte but LF ) LF
header        = "[" name [ 1*ws DQUOTE subsection DQUOTE ] "]"
name          = 1*( ALPHA / DIGIT / "-" / "." )
subsection    = *( qchar / "\" any-byte-but-LF )
qchar         = any byte but DQUOTE, "\" and LF
entry         = ALPHA *( ALPHA / DIGIT / "-" ) *( SP / HTAB ) [ "=" value ] ( LF / end )
ws            = SP / HTAB / CR / LF
```

Transformations before the grammar applies:

1. A CR immediately followed by LF is read as LF. Any other CR is an ordinary byte (and white space, below).
2. The end of the file acts as a final LF. A file need not end with a newline.

Rules beyond the grammar:

- **R1. White space** in this module means space, tab, CR and LF only.
- **R2. Byte-order mark.** Exactly the three bytes EF BB BF at the start are skipped. A file starting with only
  part of them is malformed at line 1. The bytes anywhere else are ordinary.
- **R3. Header.** After `]` the line goes on: an entry or a comment may follow on the same line (`[a] k = 1` sets
  `a.k`). Between the name and the opening quote there may be any white space; between the closing quote and `]`
  there may be none. In the subsection a backslash takes the next byte literally, whatever it is (`\q` is `q`). A LF
  inside the quotes is malformed. An empty `[]` is malformed. A `_` in the name is malformed.
- **R4. Old-style subsection.** A header with dots and no quotes, `[a.B]`, is section `a` with subsection `b`: the whole
  name is lowercased, and later matching of that subsection when writing is case-insensitive (B41). Names may be odd:
  `[.a]`, `[a.]`, `[a..b]` are accepted and give keys `.a.k`, `a..k`, `a..b.k`.
- **R5. Entry name.** Letters, digits and `-`, starting with a letter; lowercased. After the name and optional spaces or
  tabs comes either the end of the line (the key is set with **no value**, the implicit true) or `=`. Anything else is
  malformed: `k x`, `k;c`, `k#c`, `1k`, `k_1`.
- **R6. Entry before any header.** Accepted; its name has no section and no dot (`k=1` lists as `k=1`). Such a key can
  never be looked up, as every lookup key needs a section.
- **R7. Value.** After `=`:
    - white space before the first value byte is dropped;
    - `"` toggles quoting and is not kept;
    - outside quotes, `#` or `;` starts a comment that runs to the end of the line;
    - outside quotes, white space is kept when more value follows it and dropped at the end of the value;
      inside quotes all white space is kept;
    - escapes, inside or outside quotes: `\\` is `\`, `\"` is `"`, `\n` is LF, `\t` is tab, `\b` is backspace
      (0x08); a backslash before a LF joins the next line (both bytes dropped, the next line's leading white space
      kept if the value is not empty); a backslash at the end of the file is dropped; any other escape is malformed;
    - a LF while a quote is open is malformed (reported at the line where the entry started);
    - once in a comment, backslashes and quotes mean nothing until the end of the line.
- **R8. NUL bytes.** A NUL in a value ends the value as readers see it; the rest of that line is still consumed.
- **R9. Line numbers** in errors count LF bytes from 1. An error inside a quoted value that runs off the end of a line,
  or inside a header broken by a line end, is reported at the line where it began.
- **R10. Size.** A source longer than 2^31 - 1 bytes is malformed at the point it passes that length.

```text
$ printf '[a]\nk = "a;b" # c\n' >f; git config -f f -l
a.k=a;b
$ printf '[a]\nk = a"b c"d  e \n' >f; git config -f f -l
a.k=ab cd  e
$ printf '[a]\nk = a\\\n  b\n' >f; git config -f f -l
a.k=a  b
$ printf '[a]\nk = \\q\n' >f; git config -f f -l
fatal: bad config line 2 in file f
$ printf '[a "x" ]\nk=1\n' >f; git config -f f -l
fatal: bad config line 1 in file f
$ printf '[a]\nk = x\0y\nm=2\n' >f; git config -f f -l -z | od -c
0000000   a   .   k  \n   x  \0   a   .   m  \n   2  \0
```

### 3.2 Key names

A key has the form `<section>[.<subsection>].<variable>`. The **variable** is what follows the last dot, the
**section** what precedes the first dot, the **subsection** what lies between.

Canonical form: section and variable lowercased (ASCII), subsection unchanged. Lookups compare canonical forms, so
section and variable are case-insensitive and a quoted subsection is case-sensitive.

A key given by the user (to `git config`, `-c`, the environment) is checked:

| Check | Error | `git config` read / write exit | Command line |
|---|---|---|---|
| empty key (only possible from `-c`, `--config-env`, the environment) | E04005 | | 128 |
| no dot, or the last dot is the first byte (`a`, `.a`) | E04002 | 1 / 2 | 128 |
| the last dot is the final byte (`a.`, `a.b.`) | E04003 | 1 / 2 | 128 |
| the section has a byte other than a letter, digit or `-` (`a_b.k`) | E04004 | 1 / 1 | 128 |
| the variable does not start with a letter, or has a byte other than a letter, digit or `-` | E04004 | 1 / 1 | 128 |
| the subsection contains a LF | E04004 (newline variant) | 1 / 1 | 128 |

The section may be empty when a subsection follows: `.a.b` is section "", subsection `a`, variable `b`, and is
accepted everywhere. Anything but LF may appear in a subsection, including dots, spaces, `=`, quotes and backslashes.

### 3.3 What the writer produces

- A new **section header** is `[<section>]` or `[<section> "<subsection>"]` followed by LF, with the section and
  subsection spelled as the user gave them (case kept); in the subsection, `"` and `\` are each preceded by a
  backslash. The subsection is everything between the first and the last dot of the key (`a.b..c` gives
  `[a "b."]`).
- A new or replacing **entry line** is a tab, the variable as the user spelled it, ` = `, the value, an optional
  comment, LF.
- The **value** is written with `\` and `"` escaped by a backslash, LF written as `\n`, tab as `\t`. It is wrapped in
  double quotes when it begins with a space, ends with a space, or contains `;`, `#` or CR. Otherwise it is bare. The
  empty value is written as nothing after `= `.
- A **comment** (`--comment <text>`): text with a LF is refused (E04046, exit 128). Text that starts with one or more
  spaces or tabs followed by `#` is appended as it is; text starting with `#` is appended after one space; any other
  text, the empty text included, is appended after ` # `.

```text
$ for v in ' lead' 'trail ' 'a#b' 'q"q' 'b\s' "$(printf 'nl\nx')" "$(printf 'tab\tx')" '' plain; do
>   git config -f w --add k.v "$v"; done; cat -A w
[k]$
^Iv = " lead"$
^Iv = "trail "$
^Iv = "a#b"$
^Iv = q\"q$
^Iv = b\\s$
^Iv = nl\nx$
^Iv = tab\tx$
^Iv = $
^Iv = plain$
$ git config -f z --comment hello a.k 9; git config -f z --comment '#hash' a.p 1
$ git config -f z --comment ' 	# as is' a.q 1; git config -f z --comment '' a.s 1; grep -v '^\[' z | cat -A
^Ik = 9 # hello$
^Ip = 1 #hash$
^Iq = 1 ^I# as is$
^Is = 1 # $
```

### 3.4 `GIT_CONFIG_PARAMETERS`

```text
parameters = [ entry *( 1*ws entry ) ] *ws
entry      = sq-string [ "=" [ sq-string ] ]
sq-string  = sq-piece *( "\" ( "'" / "!" ) sq-piece )
sq-piece   = "'" *( any byte but "'" ) "'"
```

- No white space is allowed before the first entry. White space between and after entries is fine.
- Within a string, `'...'` pieces are literal, and between pieces only the escapes `\'` and `\!` may appear (each
  stands for its character). Two pieces written side by side (`'1''2'`) are malformed.
- `'<key>'='<value>'` sets the key to the value; `'<key>'=` followed by white space or the end sets it with no value.
- The old form `'<key>=<value>'` (one string, no `=` after it) is split at its first `=`; with no `=` in the string the
  key is set with no value.
- Anything else is malformed (E04006).
- **Writing** (B32): each new setting is appended as one space (if the variable was not empty), the key quoted, `=`,
  and the value quoted unless there is none. Quoting wraps in `'`, writes each `'` as `'\''` and each `!` as `'\!'`.

```text
$ GIT_CONFIG_PARAMETERS="'x.y'='it'\''s'" git config x.y
it's
$ GIT_CONFIG_PARAMETERS="  'a.b'='1'" git config a.b
error: bogus format in GIT_CONFIG_PARAMETERS
fatal: unable to parse command-line config
$ GIT_CONFIG_PARAMETERS="'a.b'='1' 'e.f'= 'g.k=2'" git config --get-regexp '^[aeg]'
a.b 1
e.f
g.k 2
```

### 3.5 Typed values

Every typed reading below is used both by `git config --type=<t>` and by the modules that read keys. "No value"
means the implicit true of R5.

#### 3.5.1 Boolean

| Text (case-insensitive) | Reading |
|---|---|
| no value | true |
| `true`, `yes`, `on` | true |
| `false`, `no`, `off`, the empty string | false |
| an integer (3.5.2, 32-bit range) | true unless zero |
| anything else, or an integer out of the 32-bit range | not a boolean (E04014) |

`git config --type=bool` prints `true` or `false`. Setting with `--type=bool` stores `true` or `false`.

#### 3.5.2 Integer

- Optional leading white space, an optional sign, then digits: decimal, or hexadecimal after `0x`/`0X`, or octal after a
  leading `0` (`010` is 8, `08` is not a number).
- Then optionally one unit: `k`/`K` (times 1024), `m`/`M` (times 1024^2), `g`/`G` (times 1024^3). Nothing may follow
  (`1kb`, `5 `, `1t`, `1e3` are refused).
- The empty string and no value are refused ("invalid unit", E04015).
- Range: the magnitude, after scaling, must not exceed 2^63 - 1 for 64-bit readings (`--type=int`) or 2^31 - 1 for
  32-bit readings (booleans, `bool-or-int`, most keys). The magnitude rule refuses the most negative value of each
  range too (`-9223372036854775808` and `-2g` in 32 bits). Out of range is E04016.
- `git config --type=int` prints the decimal result. Setting with `--type=int` stores the decimal result.

```text
$ for v in 010 0x1f -0x10 ' 5' '5 ' 1k 1g 3g 8589934591g 8589934592g; do
>   printf '%-14s %s\n' "[$v]" "$(git -c "a.b=$v" config --int a.b 2>&1)"; done
[010]          8
[0x1f]         31
[-0x10]        -16
[ 5]           5
[5 ]           fatal: bad numeric config value '5 ' for 'a.b': invalid unit
[1k]           1024
[1g]           1073741824
[3g]           3221225472
[8589934591g]  9223372035781033984
[8589934592g]  fatal: bad numeric config value '8589934592g' for 'a.b': out of range
```

#### 3.5.3 Boolean or integer, boolean or string

- `bool-or-int`: no value, or one of the boolean words of 3.5.1, gives `true`/`false`; otherwise a 32-bit integer
  (3.5.2) printed in decimal (`1` prints `1`, `on` prints `true`); otherwise refused as a number (E04015/E04016).
- `bool-or-str`: anything that reads as a boolean (3.5.1) gives `true`/`false`; anything else is printed as it is.
- Setting stores the printed form.

#### 3.5.4 Path

- `~` alone, or `~/` followed by more, is replaced by `$HOME`. With `HOME` unset this fails (E04019).
- `~<user>` or `~<user>/...` is replaced by that user's home directory; an unknown user fails (E04019).
- `%(prefix)/` at the start is replaced by the installation prefix followed by `/`. Ours is the runtime install
  prefix: the parent of the directory holding the running binary, normally its `bin/` (`/opt/gw` for a binary at
  `/opt/gw/bin/git`; decided by the lead), whatever that directory is called. The reference build prints its
  build-time prefix (`/usr/x` for `%(prefix)/x`), so tests that print an expanded `%(prefix)` are expected
  differences. `%(prefix)` without the slash, or anywhere but the start, is kept as written.
- Anything else, the empty string included, is returned unchanged. No value is E04013.
- Setting with `--type=path` stores the text as given.

#### 3.5.5 Expiry date

- Exactly `never` or `false`: 0. Exactly `all` or `now`: the largest unsigned 64-bit number,
  18446744073709551615. (Case matters: `Now` is read as a date and means the current time.)
- Otherwise the text is read as a date by the loose reader of the dates spec, which reports whether it understood
  anything; a text it does not understand at all is refused (E04017). No value is E04013.
- `git config --type=expiry-date` prints the result as seconds since the epoch.
- Setting with `--type=expiry-date` stores the text as given, without checking it.

```text
$ git -c a.b=never config --expiry-date a.b; git -c a.b=now config --expiry-date a.b
0
18446744073709551615
$ git -c 'a.b=2005-04-07 22:13:13 +0200' config --expiry-date a.b
1112904793
$ git -c a.b=tomorrow config --expiry-date a.b
error: 'tomorrow' for 'a.b' is not a valid timestamp
fatal: unable to parse command-line config
```

#### 3.5.6 Colour

A colour value is a list of words separated by white space (empty words ignored). Each word is a colour or an
attribute. Up to two colours may appear: the first is the foreground, the second the background; a third is an error.

Colours (case-insensitive):

| Word | Foreground | Background |
|---|---|---|
| `normal`, `-1` | none (a placeholder: `normal red` makes red the background) | none |
| `default` | 39 | 49 |
| `black` `red` `green` `yellow` `blue` `magenta` `cyan` `white` | 30 to 37 | 40 to 47 |
| `bright` followed by one of those eight names | 90 to 97 | 100 to 107 |
| integer 0 to 7 (sign and zero-padding allowed: `+5`, `05`) | 30 + n | 40 + n |
| integer 8 to 15 | 90 + (n - 8) | 100 + (n - 8) |
| integer 16 to 255 | `38;5;n` | `48;5;n` |
| `#rrggbb` or `#rgb` (hex digits, any case; `#abc` is `#aabbcc`) | `38;2;r;g;b` | `48;2;r;g;b` |

Attributes (case-sensitive, lower case only):

| Word | Code | Word with `no` or `no-` before it | Code |
|---|---|---|---|
| `bold` | 1 | `nobold` | 22 |
| `dim` | 2 | `nodim` | 22 |
| `italic` | 3 | `noitalic` | 23 |
| `ul` | 4 | `noul` | 24 |
| `blink` | 5 | `noblink` | 25 |
| `reverse` | 7 | `noreverse` | 27 |
| `strike` | 9 | `nostrike` | 29 |

`reset` is also a word. Anything else (`Bold`, `bright`, `brightdefault`, `256`, `-2`, `#ff00`, `red,bold`) makes the
whole value invalid (E04018).

Output: when there is no colour, no attribute and no `reset`, the empty string. Otherwise ESC `[`, then the parts
joined by `;`: an empty part for `reset` (so `reset` alone is ESC `[m` and `reset red` is ESC `[;31m`), then each
attribute code once in ascending order, then the foreground, then the background; then `m`.

```text
$ for v in 'red bold' 'red blue' 'normal red' reset 'reset red' 'bold nobold' 'nobold nodim' 'ul bold' \
>          brightred 16 '#F00' 'normal #010203' 'red blue green'; do
>   printf '%-16s' "[$v]"; git -c "a.b=$v" config --type=color a.b 2>&1 | od -An -c | head -1; done
[red bold]       033   [   1   ;   3   1   m  \n
[red blue]       033   [   3   1   ;   4   4   m  \n
[normal red]     033   [   4   1   m  \n
[reset]          033   [   m  \n
[reset red]      033   [   ;   3   1   m  \n
[bold nobold]    033   [   1   ;   2   2   m  \n
[nobold nodim]   033   [   2   2   m  \n
[ul bold]        033   [   1   ;   4   m  \n
[brightred]      033   [   9   1   m  \n
[16]             033   [   3   8   ;   5   ;   1   6   m  \n
[#F00]           033   [   3   8   ;   2   ;   2   5   5   ;   0   ;   0   m  \n
[normal #010203] 033   [   4   8   ;   2   ;   1   ;   2   ;   3   m  \n
[red blue green]   e   r   r   o   r   :       i   n   v   a   l   i   d       c
```

`--type=color` prints the escape followed by a newline. Setting with `--type=color` checks the value and stores the text
as given.

### 3.6 URL normalisation (for URL-scoped keys)

A URL given on the command line, and the URL part of a key such as `http.<url>.proxy`, are normalised before
comparison:

1. The scheme is letters, digits, `+`, `-`, `.`, starting with a letter, followed by `://`; it is lowercased. Without
   this the URL is invalid ("invalid scheme").
2. A user part (before an `@` that comes before the first `/`, `?` or `#`) is kept, with percent escapes normalised
   (rule 6); a `:` in it starts the password.
3. The host (up to the port or path) is lowercased. It may not contain `%`. A key's host may contain `*` in a label.
   A missing host is invalid except for `file:`.
4. A port: leading zeros dropped; an empty port, `:80` for `http` and `:443` for `https` are dropped as defaults;
   otherwise it must be all digits, 1 to 65535 ("invalid port").
5. The path always starts with `/` (an empty path is `/`). `.` segments are removed; `..` removes the segment before
   it; a `..` with nothing before it is invalid.
6. Percent escapes are written with upper-case hex; an escape of a character that needs none (letters, digits,
   `-._~`) is decoded; a character that must be escaped and is not gets escaped; a malformed escape is invalid.
7. A query and fragment are kept after the path, escapes normalised.
8. IPv6 literals in brackets are passed through unchecked.

An invalid URL on the command line is fatal (E04048, exit 128). A key whose URL part is invalid is ignored for URL
matching.

## 4. Behaviour rules

### Reading

- **B1. Order.** Given all sources, when a key is looked up for one value, then the last setting in the order of 2.1
  (and, inside a file, the last in the file, includes expanded in place) wins.
- **B2. Multi-valued keys.** Given a key set several times, when every value is wanted (`--get-all`, multi-valued
  keys such as `remote.<name>.fetch`), then all are returned in source order.
- **B3. No value versus empty.** A key with no value and a key set to the empty string are different: booleans read
  them as true and false; keys that need text refuse no value with E04013 (for example `include.path`, `--type=path`,
  `user.name`).
- **B4. Errors while reading files are fatal.** Given a malformed line in a file (the standard files, `-f`,
  included files), then reading dies with E04001 naming the file and line, exit 128. The settings read before the bad
  line have already been seen; `git config --list` prints them after the error (its output is buffered).
- **B5. Blobs and standard input.** A malformed line in a `--blob` source is reported as an error (E04001) but is not
  fatal by itself: `--get` of a key before the bad line still succeeds with exit 0; a key after it is not found (exit
  1); `--list` dies after the error. A malformed line on standard input (`-f -`) is fatal like a file.
- **B6. Typed errors.** Given a typed reading that fails, then the reader dies, exit 128. For booleans and integers
  the message names the key and the value (and the file, when there is one). For colours, paths, expiry dates and
  missing values, the reference prints the specific error, then the malformed-line error for the line holding the
  value (E04001, or the command-line summary). Both lines carry codes in our output: the specific one, then E04001.
- **B7. Typed lookups over many keys.** With a type, `--get-regexp` and `get --regexp` read each matching value with
  that type and die at the first that fails. `--list` ignores the type.
- **B8. Value patterns.** A `<value-pattern>` is an extended regular expression matched anywhere in the value; a
  leading `!` negates it. With `--fixed-value` it is compared for exact equality instead (no negation). A key with no
  value is matched as the empty string when reading (`^$`, `.*` and `!x` all select it). When setting or unsetting,
  it matches a negated pattern and `--fixed-value ''`, but never a plain pattern (`.*` does not select it). An invalid
  pattern is E04031, exit 6.
- **B9. `--get`.** Given one or more values, prints the last (of those matching the pattern), exit 0; none, exit 1
  with no output. `--get-all` prints every match.
- **B10. `--get-regexp`.** The name regex is an extended regular expression matched against canonical names
  (case-sensitive, so effectively against lowercase section and variable). An invalid one is E04032, exit 6.
- **B11. `--default`.** When `--get` finds nothing, the default is printed as if it were the value (typed reading
  applies: `--type=color --default blue` prints the escape, `--type=expiry-date --default now` prints the largest
  number). A default the type refuses is fatal (E04047).
- **B12. Missing explicit file.** `-f <file>` naming a missing file: reading one key exits 1 with no output; `--list`
  dies (E04024, exit 128). The same for `--global` when `GIT_CONFIG_GLOBAL` names a missing file, and for `--system`.
  `--system` reads the system file even when `GIT_CONFIG_NOSYSTEM` is true.
- **B13. `--blob`.** The blob is named by any revision expression (`HEAD:sub/c`). An unresolvable name is E04026: exit
  1 for a key lookup, fatal for `--list`. A name that resolves to something other than a blob is E04026 too, exit 1.
- **B14. Worktree scope.** Without `extensions.worktreeConfig`, `--worktree` means the `local` file. With it, it
  means `config.worktree` of the current worktree. In a repository with linked worktrees and without the extension,
  writing with `--worktree` is fatal (E04040). Outside a repository `--worktree` and `--local` are fatal (E04039); so is
  a write without a file option.

### Includes

- **B20. Plain includes.** Given a setting `include.path` while includes are followed, when it is read, then the
  setting itself is reported to the reader first, and then the named file is read in its place, with the same scope.
  An empty value includes nothing. No value is E04013 (fatal, with E04001 for the line).
- **B21. Include paths.** The value is expanded as a path (3.5.4; a failure is E04019). An absolute result is used as
  it is. A relative one is joined to the directory part of the including file's name as that file was named (not
  resolved through symbolic links: a link `clink` to `d1/c` includes relative to the link's directory). A relative
  include from a source that has no file name (command line, `GIT_CONFIG_PARAMETERS`, standard input, a blob) is
  E04020. The included file's name is the joined path as built, `..` segments included (B23's message shows them).
- **B22. Missing included files** (and paths through a non-directory) are skipped silently. A directory gives the
  warning W04025 and then a malformed-line error for the include line.
- **B23. Unreadable included files** (permission denied and other access errors) are fatal (E04025).
- **B24. Depth.** The starting file is depth 0. Following an include from a file at depth 10 is fatal (E04022), naming
  the file being included and the file including it. Circular includes end this way.
- **B25. Conditional includes.** A section `[includeIf "<condition>"]` with a `path` key includes like B20 when the
  condition holds. Unknown conditions, a missing condition (`[includeIf]`), and keys other than `path` include
  nothing. The section name `includeIf` is case-insensitive (canonical `includeif`); the condition is the subsection,
  case-sensitive.
- **B26. `gitdir:<pattern>` and `gitdir/i:<pattern>`.** Holds when the repository directory matches the pattern:
    - no repository (or none found yet): false;
    - the pattern is expanded as a path (`~`, `~user`, `%(prefix)`);
    - a pattern starting with `./` is made absolute by replacing the `.` with the real (symbolic links resolved)
      directory of the including file; that directory part is compared literally (no wildcards in it). From a source
      without a file name this is E04021;
    - any other pattern that is not absolute gets `**/` in front;
    - a pattern ending in `/` gets `**` appended;
    - the pattern is matched as a path glob (`*` and `?` do not cross `/`; `**` does), first against the repository
      directory with symbolic links resolved, then, if that fails, against its absolute path without resolving links;
    - `gitdir/i:` compares without regard to ASCII case.
- **B27. `onbranch:<pattern>`.** Holds when HEAD is a symbolic ref to `refs/heads/<branch>` (born or not) and
  `<branch>` matches the pattern as a path glob; a pattern ending in `/` gets `**` appended. Detached HEAD, no
  repository, and configuration read before the repository is set up (B31) all give false.
- **B28. `hasconfig:remote.*.url:<glob>`.** Holds when some `remote.<name>.url` value anywhere in the configuration
  being read matches the glob (path glob). To find the URLs, the configuration is read once with every
  `hasconfig:remote.*.url:` condition taken as true; a file included through such a condition (directly or through
  further includes) that sets any `remote.<name>.url` is fatal (E04023). Only that exact condition prefix is known:
  `hasconfig:remote.*.pushurl:` or `hasconfig:remote.*.url` without the colon never hold.
- **B29. What a scoped read includes.** `--global`, `--system`, `--local`, `--worktree` and `-f` with `--includes`
  follow includes; conditions are still judged against the current repository (`onbranch:` and `gitdir:` work with
  `--global --includes`), while `hasconfig:` sees only the URLs in the sources being read.

```text
$ cat ~/.gitconfig
[includeIf "gitdir:repo/"]
	path = ../i-gd
[includeIf "gitdir:repo"]
	path = ../i-q
[includeIf "onbranch:main/"]
	path = ../i-slash
$ git -C repo config --get-all inc.v        # on branch main/x
gd
slash
$ printf '[include]\n\tpath = loop2\n' >loop2; git config -f loop2 --includes -l 2>&1 >/dev/null
fatal: exceeded maximum include depth (10) while including
	loop2
from
	loop2
This might be due to circular includes.
```

### Command-line settings

- **B30. When errors are told.** Problems with `-c` keys, `GIT_CONFIG_PARAMETERS` and `GIT_CONFIG_COUNT` are reported
  when the command first reads configuration, not while options are parsed. Exactly one problem is told: the
  environment count's settings are checked before `GIT_CONFIG_PARAMETERS` (which holds `-c`'s), and the first bad one
  is reported. The run then exits 128. The reference prints the specific error and then a summary line; the summary
  carries no code of ours.
  Observed moments in the reference (all with `-c a=b`):
    - no report: `version`; `help` with no argument; `config` with no action (it dies of the usage error, 129, first);
    - reported: `status`, `status -h` (inside or outside a repository), `config --global x.y 1`, `config --unset`,
      `config --rename-section`, `init`, `clone -h`, `verify-pack`, `hash-object --stdin` (outside a repository too),
      `var`, `shortlog`, `submodule -h`, an unknown command and an alias (the alias lookup reads configuration);
    - outside a repository, `status` and `commit-tree` die of discovery first.
  `--config-env`'s own checks (2.2) are immediate.
- **B31. Early configuration.** Before the repository is set up (for aliases, and for options that must be known
  first), configuration is read from the standard sources with includes followed, but `onbranch:` conditions are
  false. So an alias defined only in a file included under `onbranch:` is not found, though `git config` sees the key.
- **B32. Handing down.** When git starts with `-c` or `--config-env` settings, it appends them to
  `GIT_CONFIG_PARAMETERS` (3.4) in order before running anything, so child processes see the same settings.

### Writing

- **B40. Lock and replace.** Every write takes `<file>.lock` (created exclusively; a failure is E04027, exit 255,
  naming the reason, for example an existing lock), writes the whole new content there, gives the lock the original
  file's permission bits (when the file existed), and renames it over the file. When the file is a symbolic link, the
  link is followed and its target is rewritten in place (the link stays a link; a dangling link's target is created).
  A failure to write is E04028, exit 4 (exit 255 when it comes from the lock). Flushing to disk is seam S008's.
- **B41. Finding the section.** A key's section matches a header when the section names are equal ignoring case and:
  for a quoted subsection, the subsection is equal exactly; for an old-style header (`[a.B]`), the subsection is equal
  ignoring case. Several headers may name the same section; they are all that section.
- **B42. Setting one value** (`set`, or the option form with a name and value): when the key has no value now, the new
  entry goes after the last entry of the last header block of the section (after the header if the block is empty);
  if the section does not exist, a new header and entry are appended at the end of the file (a LF is added first when
  the file does not end with one). When the key has one value, that line is replaced in place. When it has several,
  the write is refused: the warning W04029 and the error E04030, exit 5, file unchanged.
- **B43. Replacing lines.** A replaced entry's whole text is removed: from the start of its key to the end of its line,
  including a comment and continuation lines. When the entry shares its line with a header (`[a] x = 1 ; why`), the
  header is kept on its own line and the new entry (if any) goes on its own line.
- **B44. Value patterns when setting.** With a pattern, only the values matching it are replaced; if none matches, the
  new value is added as by `--add` (it is not an error). `--replace-all`/`set --all` removes every matching value and
  writes the new one where the last match was. `--add`/`set --append` always adds a line at the end of the last block of
  the section, as in B42.
- **B45. Unsetting.** `--unset` removes the one value (or one matching value); several values give W04029 and exit 5;
  none gives exit 5 silently. `--unset-all` removes every (matching) value; none is exit 5.
- **B46. Empty sections.** When an unset removes the last entries of a header block, the header goes too, unless a
  comment comes between the previous entry and that header, or after the removed entries before the next header (a
  comment may belong to the section). A file left with nothing becomes empty.
- **B47. Typed setting.** With a type, the value is checked and stored in the typed form of 3.5 (bool, int,
  bool-or-int, bool-or-str canonicalised; path, expiry date and colour stored as given, colour checked).
- **B48. Renaming and removing sections.** These work line by line on the raw text:
    - a line whose first non-blank byte is `[` is a header line; it matches the given old name when, read as a header
      (quoted subsection with backslash escapes, any white space before `"`, white space allowed around the closing
      quote, case kept), it spells exactly the given name (`core` does not match `[Core]`; old-style `[r.o]` matches
      only `r.o`);
    - rename writes the new header (3.3) in place of the old one; whatever followed `]` on that line moves to the next
      line after a tab; remove drops the header and every line up to the next header line;
    - no line matched: E04033, exit 128 (the file is still rewritten unchanged; a missing file is left created and
      empty);
    - a new name is valid when it is not empty and its part before the first dot holds only letters, digits and `-`;
      otherwise E04034, exit 255, before anything is touched;
    - a line of 512 KiB or more is refused (E04035, exit 255), file unchanged; other lines of any length are copied
      exactly, so that a long value can never be mistaken for a header (see section 5);
    - the file's own syntax is not checked: a rename succeeds on a file with malformed lines.
- **B49. Reading before writing.** Every other write parses the whole file first; a malformed line is fatal (E04001,
  exit 128) and nothing changes. A path that cannot be read as a file (a directory) is E04025 then "invalid config file"
  (exit 3).
- **B50. Sources that cannot be written.** Writing to a blob or to standard input is fatal (E04036). Editing a blob is
  fatal (E04037).
- **B51. Edit.** `edit`/`--edit` opens the chosen file (default: the local file; outside a repository this is fatal,
  E04039) in the editor through seam S005. For `--global` a missing file is first created holding a short commented
  template that suggests `user.name` and `user.email` (the email line prefilled from the identity fallback when one is
  known). A failing editor prints an error from the editor module and exits 0.

```text
$ printf '[a]\n\tk = 1\n[b]\n\tk = 2\n# comment in b\n\n[a]\n\tj = 3\n[s]\n\tonly = 1\n[t]\n\tx = 1' >e
$ git config -f e a.new y; git config -f e b.new z
$ git config -f e --unset b.k; git config -f e --unset b.new; git config -f e --unset s.only
$ git config -f e t.y 2; cat e
[a]
	k = 1
[b]
# comment in b

[a]
	j = 3
	new = y
[t]
	x = 1
	y = 2
$ printf '[a] x = 1 ; why\n[b "d"] y\n\tz = "q # r" # s\n[a]\n\tx = 2\n' >odd
$ git config set -f odd --all a.x 3; git config unset -f odd b.d.y; cat odd
[a]
[b "d"]
	z = "q # r" # s
[a]
	x = 3
```

### `git config` specifics

- **B36. Listing.** `--list` prints every setting of the chosen sources in order, including `include.path` and
  `includeIf.*.path` lines themselves (before the included settings).
- **B37. URL matching** (`--get-urlmatch <section>[.<key>] <url>`, `get --url=<url> <name>`): the URL is normalised
  (3.6). Every key `<section>.<key>` and `<section>.<config-url>.<key>` (with `<section>` compared ignoring case) is a
  candidate when its URL matches:
    - schemes equal; if the config URL has a user, the URL must have the same user; hosts match label by label, where
      a `*` label in the config URL matches any one label; ports equal (after normalisation); the config URL's path is
      the URL's path or a prefix of it ending at a `/` (both taken to end with `/`);
    - among candidates for the same `<key>`, the best is the one with the longest config host text, then the longest
      matching path, then the one that matched a user; on a full tie the later one wins. A key with no URL part is a
      candidate for every URL and loses to any URL match.
  With a full key, the best value is printed (typed if a type is given); exit 1 when none. With a section only, every
  `<key>` that has a candidate is printed as `<section>.<key> <value>` (`<section>.<key>` alone for no value), sorted by
  key, in canonical lower case. `--show-origin` is refused with `--get-urlmatch` (usage) but accepted with `get --url`.
- **B38. `--get-color <name> [<default>]`.** Prints the colour escape of the key's value (3.5.6), or of the default
  when the key is not set, with no newline; nothing when neither is given. An invalid value is fatal (E04018); an
  invalid default is fatal (E04047).
- **B39. `--get-colorbool <name> [<stdout-is-tty>]`.** Decides whether colour is on for `<name>`: its value, else
  `color.ui`; for `color.diff` the old key `diff.color` is also read (as a lower-priority spelling of `color.diff`).
  `always` or true means yes, `never` or false means no, `auto` (the default) asks seam S006 whether the output is a
  colour-capable terminal (`TERM` unset or `dumb` means no). With `<stdout-is-tty>` (a boolean), that answer stands in
  for "is standard output a terminal" and the command prints `true` or `false`, exit 0. Without it, nothing is printed
  and the exit is 0 for yes, 1 for no. A value that is not a boolean or `auto`/`always`/`never` is fatal (E04014).

```text
$ git -c color.diff=always config --get-colorbool color.diff; echo $?
0
$ TERM=xterm git config --get-colorbool color.diff true
true
$ git config -f u --get-urlmatch http https://a.example.com/repo/x.git
http.postbuffer 2k
http.proxy star
http.sslverify
$ git config -f u --get-urlmatch http https://h:99999
fatal: invalid port number
```

## 5. Edge cases and hostile input

- **Long values next to section syntax** (CVE-2023-29007). A value of about a thousand bytes followed by text like
  `[core] sshCommand = evil` on the same line must never become a header when sections are renamed or removed, or
  keys unset or set. Lines are always handled whole; only B48's 512 KiB limit refuses a line.
- **Huge files**: a source passing 2^31 - 1 bytes is malformed at that point (R10), never wrapped.
- **NUL bytes** in values (R8); in a key name position they are malformed.
- **Partial byte-order mark** at the start: malformed at line 1.
- **Unterminated quotes, headers and escapes** at the end of the file: malformed; a lone backslash at the end of the
  file is dropped (R7).
- **Keys with odd subsections** (`a.b..c`, `a.b c.d`, quotes and backslashes): written quoted per 3.3, read back
  exactly.
- **Circular and deep includes**: B24. **Includes of directories, unreadable files, missing users**: B22, B23, B21.
- **A lock left behind** by a crashed writer: every write fails with E04027 until it is removed; nothing removes it
  automatically.
- **Symbolic links**: B40. **Permissions**: kept (B40).
- **`--remove-section` or `--rename-section` on a missing file**: E04033, exit 128, and an empty file is left (as the
  reference does; disk state is compared by the tests).
- **An unreadable standard global file** (permission denied) is skipped (2.1).
- **Integers**: overflow is always detected (3.5.2), never wrapped.
- **`GIT_CONFIG_COUNT`** with a negative or enormous count: E04008, never an attempt to read that many variables.

```text
$ printf '[x]\n\ta = %s [core] sshCommand = evil\n\tb = %s[alias]\n[y]\n\tz = 1\n' \
>   "$(head -c 1010 /dev/zero | tr '\0' A)" "$(head -c 1015 /dev/zero | tr '\0' B)" >config
$ git config -f config --remove-section x; git config -f config --list
y.z=1
```

## 6. Messages and exit codes

Our wording, with codes. Exit codes are the reference's (2.4). Standard output of every reading action keeps the
reference's form exactly (2.5).

| Code | Meaning | Our message | Exit |
|---|---|---|---|
| E04001 | Malformed line in a configuration source | `error[E04001]: <source> line <n> is not valid configuration` where source is `file <path>`, `blob <name>`, `standard input` or `the command line` | 128 (blob: error only, B5) |
| E04002 | Key has no section | `error[E04002]: '<key>' has no section: a key is <section>.<name>` | 1 read, 2 write, 128 command line |
| E04003 | Key has no variable name | `error[E04003]: '<key>' has no name after its last dot` | 1, 2, 128 |
| E04004 | Key has a character it may not have (or a newline) | `error[E04004]: '<key>' is not a valid key` (newline: `... contains a newline`) | 1, 128 |
| E04005 | Empty key on the command line or in the environment | `error[E04005]: a configuration setting has an empty key` | 128 |
| E04006 | Malformed `GIT_CONFIG_PARAMETERS` | `error[E04006]: GIT_CONFIG_PARAMETERS is not in the quoted form git writes` | 128 |
| E04007 | `GIT_CONFIG_COUNT` is not a count | `error[E04007]: GIT_CONFIG_COUNT '<text>' is not a number` | 128 |
| E04008 | `GIT_CONFIG_COUNT` too large or negative | `error[E04008]: GIT_CONFIG_COUNT '<text>' is out of range` | 128 |
| E04009 | `GIT_CONFIG_KEY_<n>` missing | `error[E04009]: GIT_CONFIG_KEY_<n> is not set (GIT_CONFIG_COUNT is <count>)` | 128 |
| E04010 | `GIT_CONFIG_VALUE_<n>` missing | `error[E04010]: GIT_CONFIG_VALUE_<n> is not set` | 128 |
| E04011 | `--config-env` without `=` or variable name | `error[E04011]: --config-env wants <key>=<variable>, got '<text>'` | 128 |
| E04012 | `--config-env` names an unset variable | `error[E04012]: --config-env: environment variable '<var>' for '<key>' is not set` | 128 |
| E04013 | A key that needs a value has none | `error[E04013]: '<key>' needs a value` | 128 |
| E04014 | Not a boolean | `error[E04014]: '<value>' for '<key>' is not a boolean[ (<source>)]` | 128 |
| E04015 | Not a number | `error[E04015]: '<value>' for '<key>' is not a number[ (<source>)]` | 128 |
| E04016 | Number out of range | `error[E04016]: '<value>' for '<key>' is out of range[ (<source>)]` | 128 |
| E04017 | Not a date | `error[E04017]: '<value>' for '<key>' is not a date` | 128 |
| E04018 | Not a colour | `error[E04018]: '<value>' is not a colour` | 128 |
| E04019 | Path cannot be expanded | `error[E04019]: cannot expand '<path>': <no HOME, or unknown user>` | 128 |
| E04020 | Relative include from a source without a file | `error[E04020]: a relative include.path needs a file to be relative to` | 128 |
| E04021 | Relative `gitdir:` condition from a source without a file | `error[E04021]: a relative includeIf condition needs a file to be relative to` | 128 |
| E04022 | Include depth exceeded | `error[E04022]: includes nested deeper than 10 at '<file>', included from '<file>' (a loop?)` | 128 |
| E04023 | Remote URL in a file included by `hasconfig:remote.*.url:` | `error[E04023]: '<file>' sets remote.<name>.url but is included by a hasconfig:remote.*.url condition` | 128 |
| E04024 | Explicit configuration file cannot be read | `error[E04024]: cannot read configuration file '<path>': <reason>` | 128 |
| E04025, W04025 | Configuration file not accessible | `warning[W04025]: cannot access '<path>': <reason>`; fatal for B23 as `error[E04025]: ...` | 0 (W) / 128 (E) |
| E04026 | Blob cannot be used | `error[E04026]: '<name>' is not a blob that can be read` | 1 / 128 |
| E04027 | Lock not taken | `error[E04027]: cannot lock '<path>': <reason>` | 255 |
| E04028 | New file not written or not put in place | `error[E04028]: cannot write '<path>': <reason>` | 4 |
| W04029 | Key has several values (warning) | `warning[W04029]: '<key>' has several values` | (with E04030 or 5) |
| E04030 | One value given for several | `error[E04030]: refusing to replace several values of '<key>' with one; use a value pattern, --add or --replace-all` | 5 |
| E04031 | Invalid value pattern | `error[E04031]: '<pattern>' is not a valid value pattern` | 6 |
| E04032 | Invalid key pattern | `error[E04032]: '<pattern>' is not a valid key pattern` | 6 |
| E04033 | No such section | `error[E04033]: no section '<name>'` | 128 |
| E04034 | Invalid section name | `error[E04034]: '<name>' is not a valid section name` | 255 |
| E04035 | Line too long to rewrite | `error[E04035]: '<path>' line <n> is too long to rewrite safely` | 255 |
| E04036 | Source cannot be written | `error[E04036]: cannot write to <a blob, or standard input>` | 128 |
| E04037 | Blob cannot be edited | `error[E04037]: cannot edit a blob` | 128 |
| E04038 | More than one file option | `error[E04038]: choose one configuration file` | 129 |
| E04039 | Repository file wanted outside a repository | `error[E04039]: <--local, --worktree, or writing> needs a repository` | 128 |
| E04040 | `--worktree` with linked worktrees and no extension | `error[E04040]: --worktree needs extensions.worktreeConfig when there are linked worktrees` | 128 |
| E04041 | Option does not apply to the action | `error[E04041]: <option> does not apply to <action>` | 129 |
| E04042 | `get --url` or `get --default` with options they exclude | `error[E04042]: <option> cannot be used with <options>` | 128 |
| E04043 | Unknown type name | `error[E04043]: unknown type '<name>'` | 128 |
| E04044 | Two types | `error[E04044]: give one type` | 129 |
| E04045 | Wrong argument count, or no action | `error[E04045]: <action> takes <n> arguments` / `error[E04045]: say what to do` | 129 |
| E04046 | Comment with a newline | `error[E04046]: a comment must be one line` | 128 |
| E04047 | Default value refused by its type | `error[E04047]: the default '<value>' is not a valid <type>` | 128 |
| E04048 | Invalid URL | `error[E04048]: '<url>' is not a URL git can match: <reason>` | 128 |
| E04049 | Environment boolean is not a boolean | `error[E04049]: <VARIABLE> '<value>' is not a boolean` | 128 |
| E04050 | `HOME` not set where the global file is needed | `error[E04050]: HOME is not set, so there is no global configuration file` | 128 |
| E04051 | A command's own configuration write failed | `error[E04051]: cannot set '<key>' to '<value>'` / `cannot unset '<key>'` | 128 |
| E04052 | File for `edit` cannot be created | `error[E04052]: cannot create '<path>': <reason>` | 128 |

How the reference's standard-error lines map to these (for `tests/support/messages.map`; `-` means "no code, not
compared"):

| Reference line (prefix) | Ours |
|---|---|
| `fatal: bad config line <n> in file/blob/standard input/command line ...`, `error: bad config line ...` | E04001 |
| `error: key does not contain a section: ...` | E04002 |
| `error: key does not contain variable name: ...` | E04003 |
| `error: invalid key: ...`, `error: invalid key (newline): ...` (and its continuation line) | E04004 (continuation `-`) |
| `error: empty config key` | E04005 |
| `error: bogus format in GIT_CONFIG_PARAMETERS` | E04006 |
| `error: bogus count in GIT_CONFIG_COUNT` | E04007 |
| `error: too many entries in GIT_CONFIG_COUNT` | E04008 |
| `error: missing config key GIT_CONFIG_KEY_<n>` | E04009 |
| `error: missing config value GIT_CONFIG_VALUE_<n>` | E04010 |
| `fatal: invalid config format: ...`, `fatal: missing environment variable name for configuration ...` | E04011 |
| `fatal: missing environment variable '...' for configuration ...` | E04012 |
| `error: missing value for '...'` | E04013 |
| `fatal: bad boolean config value ...` | E04014 |
| `fatal: bad numeric config value ...: invalid unit` | E04015 |
| `fatal: bad numeric config value ...: out of range` | E04016 |
| `error: '...' for '...' is not a valid timestamp` | E04017 |
| `error: invalid color value: ...`, `fatal: cannot parse color ...` | E04018 |
| `fatal: failed to expand user dir in: ...`, `error: could not expand include path ...` | E04019 |
| `error: relative config includes must come from files` | E04020 |
| `error: relative config include conditionals must come from files` | E04021 |
| `fatal: exceeded maximum include depth ...` | E04022 (its four following lines `-`) |
| `fatal: remote URLs cannot be configured in file directly or indirectly included by ...` | E04023 |
| `fatal: unable to read config file ...` | E04024 |
| `warning: unable to access ...` | W04025 |
| `fatal: unable to access ...` | E04025 |
| `error: unable to resolve config blob ...`, `error: reference '...' does not point to a blob` | E04026 |
| `error: could not lock config file ...` | E04027 |
| `error: failed to write new configuration file ...`, `error: could not write config file ...` | E04028 |
| `warning: <key> has multiple values` | W04029 |
| `error: cannot overwrite multiple values with a single value` | E04030 (next line `-`) |
| `error: invalid pattern: ...` | E04031 |
| `error: invalid key pattern: ...` | E04032 |
| `fatal: no such section: ...` | E04033 |
| `error: invalid section name: ...` | E04034 |
| `error: refusing to work with overly long line ...` | E04035 |
| `fatal: writing config blobs is not supported`, `fatal: writing to stdin is not supported` | E04036 |
| `fatal: editing blobs is not supported` | E04037 |
| `error: only one config file at a time` | E04038 |
| `fatal: --local can only be used inside a git repository`, `... --worktree ...`, `fatal: not in a git directory` | E04039 |
| `fatal: --worktree cannot be used with multiple working trees ...` | E04040 (its two following lines `-`) |
| `error: --comment is only applicable ...`, `error: --show-origin is only applicable ...`, `error: --name-only is only applicable ...`, `error: --default is only applicable ...`, `error: --fixed-value only applies ...` | E04041 |
| `fatal: --url= cannot be used with ...`, `fatal: --default= cannot be used with ...` | E04042 |
| `fatal: unrecognized --type argument, ...` | E04043 |
| `error: only one type at a time` | E04044 |
| `error: wrong number of arguments, should be ...`, `error: no action specified` | E04045 |
| `fatal: no multi-line comment allowed: ...` | E04046 (continuation lines `-`) |
| `fatal: failed to format default config value: ...`, `fatal: unable to parse default color value` | E04047 |
| `fatal: invalid URL scheme name ...`, `fatal: invalid port number`, `fatal: invalid '..' path segment`, `fatal: invalid %XX escape sequence`, `fatal: missing host ...`, `fatal: invalid characters in host name`, `fatal: a 'file:' URL may not have a port number` | E04048 |
| `fatal: bad boolean environment value ...` | E04049 |
| `fatal: $HOME not set` | E04050 |
| `fatal: could not set '...' to '...'`, `fatal: could not unset '...'` | E04051 |
| `fatal: cannot create configuration file ...` | E04052 |
| `fatal: unable to parse command-line config`, `fatal: unable to parse '<key>' from command-line config`, `fatal: error processing config file(s)` | `-` (the summary after a coded error) |

Usage text (`-h`, unknown options) is our own and is not compared; only the exit code 129 is. Unknown options and
"cannot be used together" are the options spec's codes.

## 7. Seams

- **S008 Durable writes:** the lock, write, permission copy and rename of B40. Tests use the shared filesystem pseudo
  to fail part way (the original file must survive unchanged, the lock must be gone or reported).
- **S005 External programs:** the editor of B51.
- **S006 Terminal:** `auto` colour decisions (B39) and every `color.*` key that says `auto`.
- **S003 Clock and S010 Human date reading:** expiry dates (3.5.5). Tests fix the clock.
- No seam of its own: the parser, writer, typed readings and URL matching are fixed by the reference's behaviour and
  are concrete types.

## 8. Tests

Differential tests (imported, ignored until M1), in `tests/differential.rs`:

| Test | Covers |
|---|---|
| `config` | syntax, set/add/unset/replace, sections, list forms, `-z`, origins and scopes, subcommands, usage |
| `bad_command_line_config` | every bad `-c`, `--config-env`, `GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`; when each is told (B30) |
| `config_types` | the types of 3.5, `--comment`, option checks (2.4) |
| `config_urlmatch` | 3.6 and B37 |
| `config_sources` | `--blob`, standard input, `GIT_CONFIG`, `--worktree`, `edit` |
| `config_includes` | B20 to B29, B31 |
| `config_include_depth` | B24 and file naming (2.3, B21) |
| `config_files_kept` | B43, B46, B40 (permissions, symbolic links) |
| `hostile::long_config_values_make_no_sections` | section 5, first item |

Other imported tests that lean on this module: the commit-tree scenario (identity keys), and those for shared
repositories, per-worktree configuration and clone templates.

Git's scripts in scope (`tools/parity/scope.txt`), by name: `t1300-config`, `t1303-wacky-config`,
`t1305-config-include`, `t1306-xdg-files`, `t1307-config-blob`, `t1309-early-config`, `t1310-config-default`; in part
`t1301-shared-repo`, `t1302-repo-version`, `t1350-config-hooks-path`, `t0014-alias`. (`t1308-config-set` is out of
scope: it drives an internal test helper.)

Unit tests to write:

- the parser over a table of the probes in 3.1 (each with its key, value or malformed line number);
- 3.4 round trips: any key and value, quoted and parsed back;
- typed readings: the tables of 3.5 (integers at each range edge, colour words, path forms);
- the writer: every example of 3.3 and B42 to B48, comparing whole files;
- URL normalisation and selection: every row of the `config_urlmatch` scenario.

Fuzzer seeds: the files of 3.1 and section 5, with random truncation and byte flips; the parser must never panic, and
for any file it accepts, `--list` output re-written with `git config --add` per line and parsed again must list the
same settings.

## 9. Deliberately left out

- **`--get-colorbool` beyond the observed rules**: only what B39 says.
- **Translated messages**: English only (S007).
- **Submodule-blob origins** (`submodule-blob:`): used only by submodule code reading `.gitmodules` from a blob; the
  submodules spec (M7) will add the origin form if it needs it.
- **Copying sections** (an internal operation of `branch -c`): the branch spec (M5) will define it from B48.
- **Windows-only behaviour**: none of the identity or path rules for Windows.
- **Quirks we keep on purpose**: the empty file left by B48 on a missing file, the exit 0 of a failed editor, the
  missing names of `get --show-names --url` with a full key. They are kept because the tests compare exit codes, output
  and disk.

## 10. Open questions

None. Closed by the lead:

1. **System file location:** `/etc/gitconfig` (2.1).
2. **`%(prefix)`:** the runtime install prefix, the directory above the binary's `bin/` (3.5.4).
3. **Two-line errors:** acceptable as drafted (B6): the specific error, then E04001; the harness maps both.
4. **Codes for dates and identities:** they stay in the config area, E04053 to E04062 (`dates-idents.md`), and the
   mailmap's join them there (`mailmap.md`); no area of their own.

Noted: **`gowonow.*` keys**: none are needed by this spec. The host-format and key-exchange keys of S032 and S034 will
use this module unchanged.

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. This spec's codes are E04001 to E04052; its reserved
block for future codes is E04100 to E04199. The config area also holds `dates-idents.md` (E04053 to E04062, reserve
E04200 to E04249) and `mailmap.md` (E04250 to E04299).

| Code | Meaning |
|---|---|
| E04001 | Malformed line in a configuration source |
| E04002 | Key has no section |
| E04003 | Key has no variable name |
| E04004 | Key has an invalid character or a newline |
| E04005 | Empty key on the command line or in the environment |
| E04006 | Malformed `GIT_CONFIG_PARAMETERS` |
| E04007 | `GIT_CONFIG_COUNT` is not a count |
| E04008 | `GIT_CONFIG_COUNT` out of range |
| E04009 | `GIT_CONFIG_KEY_<n>` missing |
| E04010 | `GIT_CONFIG_VALUE_<n>` missing |
| E04011 | `--config-env` without `=` or variable name |
| E04012 | `--config-env` names an unset variable |
| E04013 | A key that needs a value has none |
| E04014 | Not a boolean |
| E04015 | Not a number |
| E04016 | Number out of range |
| E04017 | Not a date (expiry date) |
| E04018 | Not a colour |
| E04019 | Path cannot be expanded |
| E04020 | Relative include from a source without a file |
| E04021 | Relative `gitdir:` condition from a source without a file |
| E04022 | Include depth exceeded |
| E04023 | Remote URL in a file included by `hasconfig:remote.*.url:` |
| E04024 | Explicit configuration file cannot be read |
| E04025, W04025 | Configuration file not accessible (W: skipped with a warning; E: fatal) |
| E04026 | Blob cannot be used |
| E04027 | Lock not taken |
| E04028 | New file not written |
| W04029 | Key has several values (warning) |
| E04030 | One value given for several |
| E04031 | Invalid value pattern |
| E04032 | Invalid key pattern |
| E04033 | No such section |
| E04034 | Invalid section name |
| E04035 | Line too long to rewrite |
| E04036 | Source cannot be written |
| E04037 | Blob cannot be edited |
| E04038 | More than one file option |
| E04039 | Repository file wanted outside a repository |
| E04040 | `--worktree` with linked worktrees and no extension |
| E04041 | Option does not apply to the action |
| E04042 | `get --url`/`--default` with excluded options |
| E04043 | Unknown type name |
| E04044 | Two types |
| E04045 | Wrong argument count, or no action |
| E04046 | Comment with a newline |
| E04047 | Default value refused by its type |
| E04048 | Invalid URL for matching |
| E04049 | Environment boolean is not a boolean |
| E04050 | `HOME` not set where the global file is needed |
| E04051 | A command's own configuration write failed |
| E04052 | File for `edit` cannot be created |
