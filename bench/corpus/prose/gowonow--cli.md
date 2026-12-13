# Spec: command line (the program, its options, its messages and its exits)

No code, no pseudocode, no identifiers from git's source.

## 1. Purpose and boundary

This module is the program's entry point and the conventions every command shares:

- how the program is invoked, and how it picks the command to run (built in, an external `git-<name>` program, an
  alias, or a guess at a mistyped name);
- the global options before the command;
- aliases, including `!` aliases run by the shell;
- the conventions of command options (short, long, bundling, negation, abbreviation, values, `--`), and the order in
  which their errors are reported;
- exit codes;
- the form of messages on standard error, their codes, and `help E00123`;
- the message catalogue (English only, behind a seam);
- basic tracing (`GIT_TRACE`);
- how standard output is buffered, and so the order in which output and errors reach a shared file;
- arguments and paths that are not UTF-8.

It stops at: each command's own options and behaviour (their specs); config files and the meaning of `-c` values
(the config spec, M1: this module only collects them and passes them on); repository discovery (repository.md);
the pager (S005, M5: accepted and recorded here, started later); man pages and `help <command>` (M9).

## 2. Observable interface

### 2.1 Invocation names

The installed binary is named after the project, with `-git` appended. It behaves the same under any of these names
(the last component of the name it was run by):

| Name | Behaviour |
|---|---|
| the installed name, or `git` | The full program: global options, then a command. |
| `git-<command>` | Runs `<command>` as if `git <command>` had been typed (no global options are read). A `<command>` that is not built in behaves as `git` with no arguments (usage, exit 1). Aliases are not looked up under this form. |
| anything else | As `git`. |

The installed name and `git` are the only names a user needs; `git-<command>` names exist because scripts and the
transport (M7) run programs such as `git-upload-pack` by name.

### 2.2 Global options

Read from the start of the arguments until the first argument that is not a global option (the command). They are
not bundled, not abbreviated, and are case-sensitive. An unknown one is E00001 followed by the usage, exit 129.

| Option | Value | Effect |
|---|---|---|
| `-C <path>` | separate only | Change directory before anything else. May repeat; each is relative to the last. An empty path is ignored. Failure: E00008, exit 128. |
| `-c <name>=<value>` | separate only | One config setting for this run and its children. `-c <name>` alone means true. Missing: E00003, exit 129. |
| `--config-env=<name>=<variable>` | `=` or separate | As `-c`, with the value read from the environment variable. No `=`, or an empty variable name: E04011; variable not set: E04012 (the config spec's codes); all exit 128. |
| `--git-dir=<path>` | `=` or separate | Sets `GIT_DIR`. |
| `--work-tree=<path>` | `=` or separate | Sets `GIT_WORK_TREE`. |
| `--namespace=<name>` | `=` or separate | Sets `GIT_NAMESPACE`. |
| `--bare` | none | Sets `GIT_DIR` to the current directory (repository.md B1). |
| `-p`, `--paginate` | none | Page the output (recorded; the pager starts in M5). |
| `-P`, `--no-pager` | none | Do not page. The last of `-p`/`-P` wins. |
| `--literal-pathspecs`, `--glob-pathspecs`, `--noglob-pathspecs`, `--icase-pathspecs` | none | Set `GIT_LITERAL_PATHSPECS`, `GIT_GLOB_PATHSPECS`, `GIT_NOGLOB_PATHSPECS`, `GIT_ICASE_PATHSPECS` to `1`. |
| `--no-replace-objects` | none | Sets `GIT_NO_REPLACE_OBJECTS=1` (replace refs are dropped; accepted for scripts). |
| `--no-lazy-fetch` | none | Sets `GIT_NO_LAZY_FETCH=1` (partial clone is dropped; accepted). |
| `--no-optional-locks` | none | Sets `GIT_OPTIONAL_LOCKS=0`. |
| `--no-advice` | none | Sets `GIT_ADVICE=0`: no `hint:` lines. |
| `--exec-path[=<path>]` | `=` only | With a value: sets the exec path. Without: prints the exec path and exits 0. |
| `--html-path`, `--man-path`, `--info-path` | none | Print the configured directory and exit 0. |
| `--list-cmds=<kinds>` | `=` only | Lists command names (2.6). Without `=`: E00001. |
| `-v`, `--version` | none | As the `version` command; later arguments are ignored. |
| `-h`, `--help` | none | As the `help` command. |

Every variable these options set is exported to child processes, so that a child (a script, or the reference git run
by one) sees the same settings.

### 2.3 Environment variables

| Variable | Read | Meaning |
|---|---|---|
| `GIT_EXEC_PATH` | yes | The exec path (below `--exec-path=`). |
| `GIT_CONFIG_PARAMETERS` | yes, and written | The `-c` settings, for children (3.1). |
| `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>`, `GIT_CONFIG_VALUE_<n>` | yes (the config spec) | Settings from the environment; passed through untouched. |
| `GIT_TRACE` | yes | B40 to B43. |
| `GIT_ADVICE` | yes | `0` turns hints off. |
| `GIT_PREFIX` | written | For aliases and external commands (B18). |
| `GIT_DIR`, `GIT_WORK_TREE`, `GIT_IMPLICIT_WORK_TREE` | written | For `!` aliases (B18). |
| `PATH` | read, and written for children | The exec path is put first (B13). |
| `COLUMNS` | yes | Width for lists (`help -a`). |

### 2.4 Commands this module owns

| Command | Output |
|---|---|
| `version [--build-options]` | `git version <version>` and LF on standard output (B33); with `--build-options`, further lines of our own. |
| `help` (no argument), `--help`, `-h` | Our usage and a list of common commands, on standard output, exit 0. |
| `help E00123`, `help W00021` (any code) | The code's summary and explanation on standard output, exit 0; an unknown code is E00025, exit 1. Works under any invocation name, so `gowonow help E00123` and `git help E00123` are the same. |
| `help -a` | Every command we have, then the aliases defined, on standard output, exit 0. |
| `help <command>`, `<command> --help` | Opens the manual page through the man viewer (M9). Until then: E00026 ("not available yet in this version"), exit 1. |

### 2.5 Sessions from the reference

The command line:

```text
$ git                                   (usage and common commands on standard output; exit 1)
$ git -h                                (the same; exit 0)
$ git --bogus                           (unknown option, then the usage; exit 129)
$ git -C                                (no directory given; usage; exit 129)
$ git -C nowhere status
fatal: cannot change to 'nowhere': No such file or directory          (exit 128)
$ git -C repo -C sub rev-parse --show-prefix
sub/
$ git --exec-path=elsewhere --exec-path
elsewhere
$ git --config-env=a.b=NOT_SET -C repo config a.b
fatal: missing environment variable 'NOT_SET' for configuration 'a.b'  (exit 128)
$ git --work-tree repo -C repo rev-parse --show-toplevel
/w/repo/repo
```

Commands that are not built in:

```text
$ cat bin/git-foo
#!/bin/sh
echo "foo: $*"
exit 7
$ PATH=/w/bin:$PATH git -C repo/sub foo a 'b c'
foo: a b c                              (exit 7)
$ git sttus
git: 'sttus' is not a git command. See 'git --help'.

The most similar command is
	status                              (all on standard error; exit 1)
$ git -c help.autocorrect=immediate sttus
                                        (a warning, then status runs)
```

Aliases:

```text
$ git -c alias.l=l l
fatal: recursive alias: l               (exit 128)
$ git -c alias.p=q -c alias.q=r -c alias.r=q p
fatal: alias loop detected: expansion of 'p' does not terminate:
  p
  q <==
  r ==>                                 (exit 128)
$ git -c alias.x=nonexistent x          (not a command; exit 1)
$ git -c 'alias.p="unclosed' p          (cannot split; exit 128)
$ git -c 'alias.p=--git-dir=. log' p    (an alias may not change the environment; exit 128)
$ git -c 'alias.l=-c a.b=1' l           (nothing but options; exit 128)
$ git -c 'alias.p=-c a.b=2 config a.b' p
2
$ cd repo/sub; git -c 'alias.e=!echo "[$GIT_PREFIX]"; pwd; echo ${GIT_DIR-none}' e a 'b c'
[sub/]
/w/repo
none a b c
$ cd repo/.git/refs; git -c 'alias.e=!echo "[$GIT_PREFIX]"; pwd; echo $GIT_DIR $GIT_IMPLICIT_WORK_TREE' e
[]
/w/repo/.git/refs
/w/repo/.git 0
$ git -c 'alias.e=!exit 3' e            (exit 3)
$ git -c 'alias.e=!nonexistent-command x' e
                                        (the shell's "not found"; exit 127)
```

Command options (here `init`'s):

```text
$ git init --ba b1                      (an abbreviation of --bare)
$ git init --s x
error: ambiguous option: s (could be --shared or --separate-git-dir)    (then the usage; exit 129)
$ git init -qb trunk b2                 (bundled: -q, then -b with the next argument)
$ git init -bq b3                       (the initial branch is "q")
$ git init --no-q -q x                  (an abbreviation of --no-quiet; then -q wins)
$ git init --quiet=3
error: option `quiet' takes no value    (no usage; exit 129)
$ git init --object-format
error: option `object-format' requires a value                          (no usage; exit 129)
$ git init -x
error: unknown switch `x'               (then the usage; exit 129)
$ git init --shared group               (an optional value is only taken attached: "group" is the directory)
$ git init -q -- --weird                (makes a directory named --weird)
$ git for-each-ref --count=x --nope
error: option `count' expects a numerical value                         (the first error wins; exit 129)
$ git status --long -z
fatal: options '--long' and '-z' cannot be used together               (exit 128)
```

Output order when standard output and standard error go to one file:

```text
$ git rev-parse HEAD nosuch >out 2>&1; cat out
fatal: ambiguous argument 'nosuch': unknown revision or path not in the working tree.
Use '--' to separate paths from revisions, like this:
'git <command> [<revision>...] -- [<file>...]'
28dca63e6b6f3020e06062332a65726bbd7f1eda
nosuch
```

With 120 `HEAD`s before `nosuch`, the first 4096 bytes of output come first (99 full lines and 37 bytes of the
next), then the error, then the rest.

### 2.6 `--list-cmds=<kinds>`

A comma-separated list of kinds; the names of each kind are printed one per line, in order, duplicates kept:
`builtins` (built-in commands, sorted), `others` (`git-<name>` programs found on the exec path and `PATH`, sorted,
without the `git-` prefix), `alias` (alias names, as configured), `main` (built-ins and the commands we ship),
`nohelpers` (removes helper programs from what was listed so far), `parseopt` (built-ins that use the standard
option conventions), `config` (the `completion.commands` changes), and the category kinds used by completion (M9). An
unknown kind is E00001 naming it, exit 129. The lists are of our commands, which differ from the reference's (we drop
some); the differential tests record that as an expected difference.

## 3. Formats

### 3.1 `GIT_CONFIG_PARAMETERS`

This variable is how settings from `-c` and `--config-env` reach child processes, including the reference git when a
script runs it. It is read and written in the reference's form exactly.

```text
parameters = [ entry *( 1*SP entry ) ]
entry      = new-form / old-form
new-form   = quoted "=" [ quoted ]        ; key, then value (absent value: the key alone, meaning true)
old-form   = quoted                       ; "key=value" in one quoted word (read, never written)
quoted     = 1*( "'" *safe-char "'" / "\'" / "\!" )
safe-char  = %x00-26 / %x28-FF            ; anything but a single quote
```

- Writing: each `-c` (and `--config-env`) adds one new-form entry at the end, in order: the key and the value are each
  shell-quoted: wrapped in single quotes, each single quote written as `'\''`, and each `!` as `'\!'`.
- An existing value of the variable is kept, and the new entries follow it, separated by one space.
- Reading: as written, plus the old form; any other text is a config error (the config spec's code).

### 3.2 Splitting an alias

An alias's value that does not start with `!` is split into words:

- words are separated by runs of spaces and tabs;
- a double-quoted or single-quoted stretch is part of a word, and keeps its spaces; a backslash outside single quotes
  makes the next byte literal;
- trailing white space yields one empty last word (the reference does this; `alias.l=log --format=%s ` then passes an
  empty argument);
- leading white space yields an empty first word, which names no command (E00016);
- an unclosed quote is E00015; a backslash at the very end is E00015.

### 3.3 A message line on standard error

```text
coded     = error-line / warning-line
error-line   = "error[" "E" 5DIGIT "]: " text LF
warning-line = "warning[" "W" 5DIGIT "]: " text LF
hint      = "hint: " text LF
detail    = 2SP text LF                   ; further lines of a coded message
```

- `error` is used for every error, fatal or not. A fatal one ends the command with exit 128 (129 for usage errors);
  there is no separate word for fatal (decided here; question Q1).
- Warnings have their own W codes (decided by the user): `warning[W00309]: ...`. W codes live in the same areas
  (the same number ranges) as E codes, numbered on their own: E00123 and W00123 are different codes unless the
  register (`specs/errors.md`) says that one condition, reported either way, uses the same number with both letters.
  The differential
  harness reads codes as `<word>[E<digits>]:` and `<word>[W<digits>]:`, so it compares warnings by code too; the
  letter is part of the code compared.
- Hints are uncoded and never compared; `--no-advice`, `GIT_ADVICE=0` and the `advice.*` keys turn them off.
- Lines that scripts match keep the reference's form and stay uncoded (each command's spec lists them).

### 3.4 A trace line

```text
trace-line = time SP "trace: " event LF
time       = 2DIGIT ":" 2DIGIT ":" 2DIGIT "." 6DIGIT      ; local wall-clock time
```

`event` is our own text (B42). The reference adds a source location between the time and `trace:`; we do not.

## 4. Behaviour rules

### Starting

**B1 (arguments are bytes).** Given any argument, then it is kept as the bytes the system passed, never converted,
never rejected for not being UTF-8. Option names are ASCII; option values, paths, alias values, branch names and
messages are bytes. Output that echoes an argument writes the same bytes.

**B2 (signals).** Given the program starts, then a closed pipe on standard output ends the program as the reference
does: the exit status is 141 (killed by `SIGPIPE`, or exiting with 141 where the signal is ignored), with nothing
printed. Standard output closed before start is not an error (output is discarded, exit as normal).

**B3 (global options).** Given the arguments, then 2.2's options are read in order until the first non-option, which
is the command. After them, no command: the usage and common commands on standard output, exit 1.

**B4 (`-C`).** Given several `-C`, then each changes directory in turn, before discovery and before any relative
`--git-dir`, `--work-tree` or `GIT_DIR` is resolved (they are resolved from the final directory).

### Choosing what to run

**B5 (dispatch order).** Given the command name `<name>`, then the first that applies runs:

1. a built-in command of that name;
2. an executable `git-<name>` found on the exec path, then on `PATH` (B13);
3. an alias `alias.<name>` (B14 to B21);
4. a guess at a mistyped name (B22);
5. E00012, exit 1.

So an alias never hides a built-in, and an external program hides an alias of the same name.

**B6 (`-h` and `--help` after a command).** Given `<command> -h`, then the command's usage and option list are printed
on standard output and the exit is 129, before any repository is looked for, so it works anywhere (also in someone
else's repository, or in one we refuse). Given `<command> --help`, then as `help <command>`. Given an alias name with
`--help` or `-h`, then a line saying what the alias expands to is printed on standard error first.

**B7 (`version`).** Given `version` or `--version`, then 2.4's line is printed and nothing else is read: no
repository, no config beyond what the global options need.

### External commands

**B8 (running `git-<name>`).** Given B5.2, then the program is run with the remaining arguments, in the original
current directory (after `-C`), without discovering a repository first and without setting `GIT_PREFIX`, `GIT_DIR`
or `GIT_WORK_TREE` (unless the global options set them); it gets the exported global settings and B13's `PATH`, and
its exit status becomes ours.

**B9 (scripts without a `#!` line).** Given an executable `git-<name>` that the system cannot run directly because it
has no interpreter line, then it is run with `/bin/sh` (as the shell does).

**B10 (broken programs).** Given `git-<name>` exists and is executable but cannot be started (its interpreter is
missing), then E00020 naming it, exit 128.

**B11 (not executable).** Given `git-<name>` exists without execute permission, then it is not a command (B5 goes on).

**B12 (exec path default).** Given no `--exec-path=` and no `GIT_EXEC_PATH`, then the exec path is the directory
holding the running binary (decided by the lead). Installations put `git` (a link to our binary) and any
`git-<name>` helpers there, so children that run `git` get us.

**B13 (`PATH` for children).** Given any child process, then its `PATH` has the exec path first, then our own
`PATH`, and `GIT_EXEC_PATH` is set to the exec path.

### Aliases

**B14 (lookup).** Given B5.3, then the alias is the last value of `alias.<name>` in config (all scopes, including
`-c`), compared without regard to case. Aliases are not looked up when invoked as `git-<name>` (2.1).

**B15 (plain aliases).** Given a value not starting with `!`, then it is split (3.2); leading global options in it
(`-c`, `-C`, `-p`, `-P`, `--exec-path`, `--no-advice` and the rest of 2.2) apply as if typed; options that change the
repository or its environment (`--git-dir`, `--work-tree`, `--bare`, `--namespace`) are E00018, exit 128. The first
remaining word replaces the alias name; the rest are put before the user's arguments.

**B16 (chains).** Given the expansion names another alias, then that one expands too, and so on. An alias whose
expansion names itself directly is E00013; a longer cycle is E00014, which lists the chain from the first alias,
marking where the loop starts and ends. Both exit 128.

**B17 (empty or unknown).** Given the expansion has no word left after its global options, then E00017, exit 128.
Given its command word names nothing (not built in, no `git-` program), then E00016 naming the alias and the word,
exit 1. An empty value (`alias.l=`) is E00016 too.

**B18 (`!` aliases).** Given a value starting with `!`, then the rest is run as a program through S005:

- when it contains no shell special characters and no white space, it is run directly with the user's arguments;
  if it cannot be started, E00019 naming it, exit 128;
- otherwise it is run as `/bin/sh -c '<rest> "$@"' '<rest>' <user's arguments...>` (with `"$@"` appended only when
  there are arguments), so the arguments reach the end of the command;
- it runs at the top of the work tree when there is one, else in the current directory;
- `GIT_PREFIX` is set to the prefix (repository.md B9), empty when there is none;
- when the repository has no work tree and was found by discovery, `GIT_DIR` is set to the absolute git directory and
  `GIT_IMPLICIT_WORK_TREE` to `0`; when `--git-dir` or `--work-tree` were given, `GIT_DIR` and `GIT_WORK_TREE` keep
  the values given; when the alias runs in a work tree found by discovery, neither is set;
- outside a repository it runs in the current directory with `GIT_PREFIX` empty;
- its exit status becomes ours, whatever it is (127 when the shell cannot find the program).

**B19 (`!` aliases in someone else's repository).** Given the repository is refused (repository.md B12, B14), then
its config is not read, so its aliases do not exist; an alias from protected config still runs (outside any
repository).

**B20 (flushing before a child).** Given any child process is started, then our standard output is flushed first, so
its output follows ours.

**B21 (`--help` for an alias).** Given `<alias> --help`, then the line saying what it expands to is printed (standard
error), then: for a `!` alias, nothing more (exit 0); for a plain alias, help for the command it names.

### Mistyped commands

**B22 (suggestions).** Given no command matches, then candidates are built-in commands, `git-<name>` programs and
aliases whose names are close to the typed one (a small number of single-character insertions, deletions,
substitutions or swaps), or that the typed name is a prefix or part of. When there are candidates, E00012 is followed
by uncoded lines naming the best (several when they tie). When `help.autocorrect` says so and there is exactly one
best candidate, it runs instead:

| `help.autocorrect` | Behaviour |
|---|---|
| unset, `0`, `false`, `show`, `never` | Suggest only (`never`: not even suggest). Exit 1. |
| `1`, `immediate`, `true`, a negative number | Warn (W00021) and run the candidate at once. |
| a positive number `n` | Warn and wait `n` tenths of a second (through S003), then run it. |
| `prompt` | Ask through S006 whether to run it; without a terminal, as unset. |
| anything else | A config value error (the config spec's code), exit 128. |

The exact closeness measure is ours; the differential tests check that `sttus` and `stats` choose `status`, `comit`
chooses `commit`, `xyzzy` gets no suggestion, and exit statuses.

### Command options (the standard conventions)

These hold for every command that uses the standard conventions (all of ours except `rev-parse`, which has its own:
repository.md 2.4).

**B23 (forms).** Given a short option `-x`, then it may be bundled with others (`-qb`): each letter is an option, and
the first that takes a value takes the rest of the bundle as its value (`-bq` sets `b` to `q`), or, if nothing is
left, the next argument. Given a long option `--name`, then a required value is `--name=<value>` or the next
argument (even one starting with `-`); an optional value is only ever `--name=<value>` (for short options, only
attached, `-x<value>`).

**B24 (negation).** Given a long option that can be negated, then `--no-<name>` turns it off or clears its value;
options whose name starts with `no-` are negated by dropping it (`--no-verify` and `--verify`). `--no-no-<name>` is
not an option. Negation takes no value.

**B25 (abbreviations).** Given `--<prefix>` that is not exactly an option, then it stands for the one long option
(or its `--no-` form) that starts with it. Exact matches always win. When several start with it, E00002 lists two of
them, exit 129, then the usage. Abbreviations work for the `--no-` forms too (`--no-q` for `--no-quiet`).

**B26 (order and repetition).** Given options and other arguments interleaved, then options are recognised anywhere
before `--` or `--end-of-options`, unless the command says it stops at the first non-option. Later occurrences of an
option override earlier ones, except for options that collect a list.

**B27 (`--`).** Given `--`, then every later argument is not an option, and `--` itself is not passed on as an
argument (a command that cares, such as one taking pathspecs, is told it was there). `--end-of-options` does the same
for commands that take revisions.

**B28 (values).** Given an option that takes a number, then the value is a decimal integer, with `k`, `m` or `g` (any
case) where the option allows a size; anything else is E00005. Given an option with a fixed set of values, then
another value is E00005 naming the option.

**B29 (order of option errors).** Given several errors, then the first one met, reading left to right, is the one
reported, and nothing after it is looked at:

1. while reading each option in turn: unknown option (E00001), ambiguous abbreviation (E00002), missing value
   (E00003), unwanted value (E00004), invalid value (E00005). Exit 129;
2. after all options are read: options that cannot be used together (E00006), then wrong arguments (E00007, exit
   129).

E00001 and E00002 are followed by the command's usage; E00003, E00004 and E00005 are not. `-h` anywhere among the
options (B6) wins only if it is met before an error.

**E00006's exit status is the reference's, per command.** The reference reports some conflicts as usage errors (exit
129) and others as fatal errors (exit 128). Probed at the reference:

```text
$ git cat-file -s -t HEAD                      error: options '-t' and '-s' cannot be used together     129
$ git cat-file --batch --batch-check           error: only one batch option may be specified             129
$ git cat-file -p --batch                      fatal: '-p' is incompatible with batch mode (then usage)  129
$ git cat-file --buffer                        fatal: '--buffer' requires a batch mode (then usage)      129
$ git hash-object --stdin --stdin-paths        error: Can't use --stdin-paths with --stdin (then usage)  129
$ git tag -l -d                                error: options '-d' and '-l' cannot be used together      129
$ git status --long -z                         fatal: options '--long' and '-z' cannot be used together  128
$ git init --bare --separate-git-dir=x y       fatal: options '--separate-git-dir' and '--bare' ...      128
$ git switch -c a -C b                         fatal: options '-c', '-C', and '--orphan' ...             128
```

So: E00006 exits 129 for every conflict of `cat-file` and `hash-object` (`plumbing-objects.md` section 6), and 128
for every other command unless that command's spec says 129 for a given pair. Each command's spec lists its
conflicts with their exit status; the code is E00006 either way.

**B30 (`-h` text).** Given `-h`, then the usage lines and the option list are ours (written fresh for each command),
on standard output, exit 129. Our usage lines start `usage: git <command>` so that scripts that grep for the word
`usage` still find it.

### Exit codes

**B31.** The program exits with:

| Status | When |
|---|---|
| 0 | Success. |
| 1 | No command given; not a command (E00012); an alias names no command (E00016); a command's own "false" answer (such as `rev-parse --verify -q` finding nothing); `help` with an unknown code. |
| 128 | Every fatal error (each module's table says which). |
| 129 | Usage errors: B29.1, wrong arguments, `-h`, the conflicts B29 lists as usage errors. Global option errors. |
| 141 | Standard output was a pipe that closed (B2). |
| other | The exit status of an external command or `!` alias, passed through. |

### Messages

**B32 (form).** Given a message for people, then it is written to standard error in 3.3's form, its text taken from
the message catalogue (S007) by key, with the error code fixed by the key. Each message is one line, with any further
detail on indented lines; paths and names in it are quoted with single quotes, their bytes written as they are.

**B33 (version line).** Given `version`, then the line is `git version 2.47.3.gowonow.<our version>` (decided by the
user): scripts that parse `git version X.Y.Z` still read the reference level we are compatible with, and the suffix
follows the form other distributions use. The `running_git` steps that print it are expected differences.

**B33a (not available yet).** Given a command, option or option value that the reference has and that we will
implement in a later milestone (each spec marks them deferred, such as `commit-tree -S` until M5, `cat-file
--filters` until M2, and `help <command>` until M9), then it is refused with E00026, "not available yet in this
version", naming what was asked for and the milestone it arrives in; exit 128 (1 for `help <command>`, as in 2.4).
It is never reported as an unknown option: the option exists, we just do not have it yet (decided by the lead). Things
we drop for good are not deferred: their specs give them their own codes.

**B34 (help for a code).** Given `help E<digits>` or `help W<digits>`, then the code's one-line summary, a blank line,
and its explanation (what causes it, what to do) are printed on standard output. The explanations are written as one
file per code under `docs/errors/` in our repository (`docs/errors/E00123.md`), and the build turns them into the
English catalogue (S007), so the installed program needs no source tree. A retired code is explained and marked
retired. A code we never published: E00025, exit 1. Codes are matched exactly (`E00123`, `W00021`; the case of the
letter does not matter). A number allocated to a condition reported either way explains both letters.

**B35 (the catalogue).** Given any message, then its wording comes from S007's English catalogue: no message text is
written inline in a command. Only English exists; `LANG`, `LC_ALL`, `LC_MESSAGES` and `LANGUAGE` are not read. Lines
that scripts match (standard output, porcelain formats, the few standard-error lines each spec marks as kept) are
not in the catalogue and never change.

**B36 (one message, once).** Given a failure, then it is reported once, where the command stops (black: log an error
once, where it stops); a lower layer returns it, it does not print it.

### Output buffering and order

**B37 (standard error).** Given any message on standard error, then it is written at once, unbuffered, a whole line
in one write.

**B38 (standard output).** Given standard output is not a terminal, then it is buffered in blocks of 4096 bytes:
each time 4096 bytes are waiting, exactly those are written; the rest is written when the command ends, whether it
succeeds or fails (after its error message). Given standard output is a terminal, then it is written at each newline.
This reproduces the order the reference's output reaches a file shared with standard error, which scripts and the
`outputs_into_one_file` test depend on.

**B39 (flushing points).** Given a child process is about to start (B20), or a command asks for input on a terminal,
then standard output is flushed first. Commands that the reference runs as separate processes and which write
through their own buffer (named in their specs, for example `stash` and `diff` run from `rebase --autostash`) flush
what is waiting before they start their part.

**B40 (write failures).** Given a write to standard output fails for any reason other than a closed pipe (B2) or a
descriptor closed before start, then E00024 naming the system's reason, exit 128 (`git rev-parse HEAD >/dev/full`
reports "no space left on device").

### Tracing

**B41 (`GIT_TRACE` values).** Given `GIT_TRACE`, then: unset, empty, `0` or `false` means off; `1`, `2` or `true`
means standard error; another number from 3 to 9 means that open file descriptor; an absolute path means that file,
opened for appending (created if missing); anything else: a warning (W00022) saying that only absolute paths are
accepted for files, and off.

**B42 (what M1 traces).** Given tracing is on, then one line (3.4) is written for each of: a built-in command about
to run (`command: git <arguments>`, each argument shell-quoted only when needed); an alias expanded (`alias: <name>
=> <words>`); an external program about to start (`start: <program and arguments>`, showing the exact `/bin/sh -c
...` line for `!` aliases). The event words are ours; nothing compares them with the reference's. Later milestones
add their own events.

**B43 (trace failures).** Given the trace target cannot be opened or written (a closed descriptor, a directory),
then one warning (W00023) and tracing turns off; the command itself carries on unaffected.

**B44 (other trace variables).** `GIT_TRACE_SETUP`, `GIT_TRACE_PACKET` and the rest come with the modules they trace;
trace2 is dropped.

### Arguments and paths that are not UTF-8

**B45.** Given names, messages, values or paths that are not UTF-8 (the `not_utf8` test: ref names with bytes `0xFF`,
config sections and values in Latin-1, commit messages in Latin-1), then every layer keeps them as bytes: arguments
(B1), config values, ref names, file names, commit text, and output. Nothing is replaced with U+FFFD, and nothing is
refused for its encoding. Conversions between encodings happen only where a command's spec asks for one (S022, M4).

## 5. Edge cases and hostile input

- **An argument with an embedded NUL:** impossible from the system; not handled.
- **A huge number of arguments, or a very long one:** handled; no fixed limits.
- **An alias that expands to itself through a hundred others:** E00014 lists the chain; no stack overflow (the chain
  is followed with a list of names seen, not recursion).
- **An alias defined in someone else's repository:** never read (B19).
- **`-c` with a key that has no section** (`-c 'Bad Key=1'`): accepted on the command line; it is a config error only
  when config is read (the config spec's code), so `version` still works.
- **`--config-env` naming a variable that holds non-UTF-8 bytes:** the bytes become the value.
- **`GIT_CONFIG_PARAMETERS` that is malformed:** a config error when config is read, not at start.
- **`GIT_TRACE` naming a relative path:** warning, no tracing (B41); never writes into the work tree.
- **Standard output and standard error the same pipe, closed early:** B2.
- **`help E99999999` or `help Ex`:** E00025.
- **`-C` to a directory we may not enter:** E00008 with the system's reason.

## 6. Messages and exit codes

| Code | When | Exit |
|---|---|---|
| E00001 | An option (long, short or global) that does not exist; an unknown `--list-cmds` kind | 129 |
| E00002 | A long-option abbreviation that matches several options | 129 |
| E00003 | An option that needs a value was given none (`-C`, `-c`, `--git-dir`, `--namespace`, `--config-env` alone too) | 129 |
| E00004 | An option that takes no value was given one | 129 |
| E00005 | An option's value is not valid (not a number, not one of its values) | 129 |
| E00006 | Options that cannot be used together | 128, or 129 where the reference treats the pair as a usage error (B29) |
| E00007 | The command was given the wrong arguments (too many, too few) | 129 |
| E00008 | `-C` could not change to the directory | 128 |
| E00009 to E00011 | Withdrawn before publication: duplicates of the config spec's E04011 and E04012, which `--config-env` uses | |
| E00012 | Not a command (with suggestions as further lines) | 1 |
| E00013 | An alias that expands to itself | 128 |
| E00014 | Aliases that expand in a loop (the chain listed) | 128 |
| E00015 | An alias value that cannot be split (unclosed quote, final backslash) | 128 |
| E00016 | An alias whose command is not a command, or is empty | 1 |
| E00017 | An alias with nothing but global options | 128 |
| E00018 | A plain alias that changes the repository or environment (`--git-dir` and the like) | 128 |
| E00019 | A `!` alias's program could not be started | 128 |
| E00020 | An external `git-<name>` program could not be started | 128 |
| W00021 | Warning: running the command we guessed for a mistyped one | (none) |
| W00022 | Warning: a `GIT_TRACE` value we do not understand | (none) |
| W00023 | Warning: the trace could not be written; tracing is off | (none) |
| E00024 | Standard output could not be written | 128 |
| E00025 | `help` was asked about a code (E or W) that does not exist | 1 |
| E00026 | Not available yet in this version: a deferred command, option or value, with the milestone it arrives in (B33a) | 128; 1 for `help <command>` |

The register (`specs/errors.md`) is the authority for these numbers. This spec's block is E00001 to E00099 (W codes
share it); E00027 to E00099 are reserved for its future codes.

## 7. Seams

- **S005 External programs:** `git-<name>` programs, `!` aliases (directly, or through `/bin/sh -c`), and later the
  pager and the man viewer. The recorder pseudo checks the exact program, arguments, directory and environment of
  B18.
- **S006 Terminal:** whether standard output is a terminal (B38's line buffering), and `help.autocorrect=prompt`.
- **S007 Message catalogue:** every message's wording, and `help E00123`. The test pseudo returns keys, so tests
  assert on codes and keys.
- **S003 Clock:** the `help.autocorrect` delay, and the trace's time stamp.

The closeness measure for suggestions (B22) is a concrete function, not a seam: one answer is enough, and the catalogue
lists no seam for it.

## 8. Tests

### Differential (imported with `#[ignore = "M1"]`)

| Test | What it covers here | Notes |
|---|---|---|
| `running_git` | B3 to B22, 2.2, 2.4, 2.6, B41 | Expected differences: our usage, `-h` and `help` texts, the command lists (2.6), the version line (B33), `--html-path`/`--man-path`/`--info-path` values, man pages (M9) |
| `option_errors_in_order` | B23 to B29 | Its commands come from M2 to M8; each step passes once its command exists |
| `outputs_into_one_file` | B37 to B39 | The `rev-parse` steps are M1; `checkout`, `switch`, `rebase`, `merge` steps wait for M5 and M6 |
| `not_utf8` | B1, B45 | Needs refs (M2), commits and logs (M4, M5), `rebase` and `cherry-pick` (M6) |

### git's scripts in scope (`t/`), by name

`t0005-signals` (exit statuses, the closed pipe), `t0012-help` (`-h` exit 129, `help -a`; manual pages wait for M9),
`t0014-alias`, `t0018-advice` (`--no-advice`, `GIT_ADVICE`), `t0041-usage`, `t0056-git-C`, `t1309-early-config` (the
`-c` and alias settings read before the repository), `t1517-outside-repo` (`-h` outside a repository). Option parsing
itself was tested in the reference by an internal unit test that is out of scope; our unit tests below replace it.

### Unit tests

- The option parser over a table: bundles, attached and separate values, optional values, `--no-`, abbreviations
  (unique, ambiguous, exact winning), `--`, `--end-of-options`, and B29's order for every pair of errors.
- 3.1: round trip of `-c` values with quotes, `!`, spaces, newlines and non-UTF-8 bytes; reading the old form; reading
  what the reference writes.
- 3.2: alias splitting, including trailing and leading white space.
- B38: a writer with a 4096-byte block, and its order against standard error, with a fake clock-free sink.
- B41: each `GIT_TRACE` value.
- Every code in section 6 has a catalogue entry and a `docs/errors/` file (S007's invariant).

### Fuzzer seeds

- The options grid that `option_errors_in_order` came from (`tests/fuzz/options/`): random option lists for each
  command, comparing exit statuses and codes with the reference.
- `GIT_CONFIG_PARAMETERS` strings.
- Alias values for 3.2.

## 9. Deliberately left out

- **Translations:** English only; the seam stays (S007).
- **trace2** and the performance and event targets: dropped by the plan.
- **The reference's usage and help texts:** ours are written fresh.
- **`--super-prefix`:** not an option in the reference version we match either.
- **`info` help pages:** `--info-path` prints a directory; we ship no info pages.
- **Matching the reference's closeness measure exactly** (B22): only its observable choices in the tests are kept.

## 10. Open questions

Closed:

- **Q2 (user): the version line:** `git version 2.47.3.gowonow.<our version>` (B33).
- **Q3 (lead): the default exec path:** the directory holding the running binary (B12).
- **Q4 (user): warning codes:** `warning[W01234]: ...`, in the same areas as E codes, numbered on their own (3.3); the
  harness reads both.
- **Deferred features (lead):** one general code, E00026 (B33a).
- **E00006's exit status:** probed per command (B29).

Still open:

- **Q1 (for the user): one word for fatal and non-fatal errors.** Decided here as `error[E...]` for both, with the
  exit status telling them apart; a separate `fatal[E...]` would also satisfy the harness.
- **Q5 (for the spec team, config): where `-c` key errors are reported.** This spec leaves malformed `-c` keys to the
  config spec's codes, reported when config is first read, as the reference does.
