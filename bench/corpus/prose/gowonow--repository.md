# Spec: repository (finding, checking and laying out a repository)

No code, no pseudocode, no identifiers from git's source.

## 1. Purpose and boundary

This module answers, for every command that needs one, "which repository, which work tree, and where am I in it?"
It also creates repositories (`init`) and answers the location questions of `rev-parse`.

It covers:

- **discovery:** from the current directory, or from what the environment and the global options name, find the
  repository directory (the *git directory*), the *common directory* (the same, except in a linked work tree), the
  work tree if there is one, and the *prefix* (the current directory relative to the top of the work tree);
- **safety:** refusing someone else's repository, and refusing a bare repository that was found only by being there;
- **format:** reading `core.repositoryFormatVersion` and `extensions.*`, and refusing what we cannot honour;
- **layout:** the directories and files a new repository has;
- **`init`** (and its old name `init-db`);
- **`rev-parse`**, the M1 subset: the location queries and `--verify` of object IDs.

It stops at:

- reading config files (the config spec, M1): this module asks the config reader for values; it decides which config
  scopes count for the safety checks;
- refs, symbolic refs, worktree administration and revision syntax beyond object IDs (M2 and M4); this module only
  reads `HEAD` far enough to decide whether a directory is a repository;
- the object store itself (M1, its own spec): `rev-parse --verify` asks it whether an ID, or an abbreviation,
  names an object;
- the command line (cli.md): global options such as `-C`, `--git-dir`, `--work-tree` and `--bare` are parsed there
  and handed to discovery as settings.

## 2. Observable interface

### 2.1 Environment variables read

| Variable | Meaning |
|---|---|
| `GIT_DIR` | The git directory, named outright. Relative to the current directory (after `-C`). Turns discovery off. |
| `GIT_WORK_TREE` | The top of the work tree. Relative to the current directory. |
| `GIT_COMMON_DIR` | The common directory, named outright (rare; linked work trees normally say it in a file). |
| `GIT_OBJECT_DIRECTORY` | Where objects live, if not in the common directory's `objects`. Also counts for the repository check (B4). |
| `GIT_CEILING_DIRECTORIES` | Colon-separated absolute directories discovery never moves up into. |
| `GIT_DISCOVERY_ACROSS_FILESYSTEM` | A boolean; when true, discovery may move up onto another filesystem. |
| `GIT_DEFAULT_HASH` | The object format for a new repository, when `--object-format` is not given. |
| `GIT_TEMPLATE_DIR` | The template directory for `init`, when `--template` is not given. |
| `GIT_TEST_ASSUME_DIFFERENT_OWNER` | Test only: when true, every repository is taken to be someone else's (B13). |
| `GIT_TEST_DEFAULT_INITIAL_BRANCH_NAME` | Test only: when not empty, the initial branch of a new repository where `init.defaultBranch` is not set (B26). |
| `SUDO_UID` | When the effective user is root, the user a repository may belong to as well (B12). |

### 2.2 Environment variables set for child processes

When a command runs another program (an alias, a hook, an external `git-<name>` command), discovery's result is
passed on as cli.md describes: `GIT_DIR`, `GIT_WORK_TREE`, `GIT_PREFIX`, and `GIT_IMPLICIT_WORK_TREE=0` when the
repository was found with no work tree. They follow the reference exactly, because the child may be the reference
git or a script.

### 2.3 Config keys read

| Key | Where it counts | Meaning |
|---|---|---|
| `core.repositoryFormatVersion` | repository config | 0 or 1; anything above 1 is refused (B16). |
| `extensions.*` | repository config | B17 to B20. |
| `core.bare` | repository config | Whether the repository has no work tree. |
| `core.worktree` | repository config | The work tree, relative to the git directory. |
| `safe.directory` | protected config only | Repositories of other users that may be used (B12). |
| `safe.bareRepository` | protected config only | `all` (the default) or `explicit` (B14). |
| `core.sharedRepository` | repository config | Permissions of what is written (B29). |
| `init.defaultBranch` | any | The initial branch of a new repository. |
| `init.defaultObjectFormat` | any | The object format of a new repository, below `GIT_DEFAULT_HASH`. |
| `init.templateDir` | any | The template directory, below `GIT_TEMPLATE_DIR`. |

*Protected config* is the system file, the global files (`~/.gitconfig` and the XDG one, and what they include), and
the command line (`-c`, `--config-env`, and their environment forms). It never includes a repository's own config
or a work tree's config: a repository cannot vouch for itself.

### 2.4 Commands

**`init [-q | --quiet] [--bare] [--template=<dir>] [--separate-git-dir <dir>] [--object-format=<format>]
[--ref-format=<format>] [-b <name> | --initial-branch=<name>] [--shared[=<permissions>]] [<directory>]`**

- `<directory>` is created (with its parents) if it does not exist. Without it, the current directory is used.
- More than one `<directory>` is a usage error (exit 129).
- `init-db` is the same command.
- On success, standard output has exactly one line (unless `-q`), which scripts match and which keeps the reference
  form: `Initialized empty Git repository in <absolute git directory>/`, or `Reinitialized existing Git repository in
  <absolute git directory>/`. In a shared repository (B29) the words are `Initialized empty shared Git repository` and
  `Reinitialized existing shared Git repository`.

**`rev-parse`**, the M1 subset. Each option prints one line, in the order the options are given:

| Option | Prints |
|---|---|
| `--git-dir` | The git directory: `.` if it is the current directory, `.git` if it is `.git` in the current directory, else absolute. With `GIT_DIR` or `--git-dir` given, the value as given. |
| `--absolute-git-dir` | The git directory, always absolute. |
| `--git-common-dir` | The common directory: relative to the current directory when the git directory is found by discovery inside a work tree (`../.git` from a subdirectory), `.` for a bare repository at the current directory, else absolute. |
| `--show-toplevel` | The absolute top of the work tree. With no work tree: error, exit 128. |
| `--show-prefix` | The prefix with a trailing `/`, or an empty line at the top or outside the work tree. |
| `--show-cdup` | `../` once per level of the prefix, or an empty line at the top. Outside a work tree: nothing at all. |
| `--is-inside-work-tree` | `true` or `false`. |
| `--is-inside-git-dir` | `true` or `false`. |
| `--is-bare-repository` | `true` or `false`. |
| `--is-shallow-repository` | `true` if the common directory has a non-empty `shallow` file, else `false`. |
| `--show-object-format[=storage\|input\|output]` | `sha1` or `sha256`. Without the mode, or with any of the three, the repository's format (until M7's translation, all three are the same). Another mode: error, exit 128. |
| `--verify [-q \| --quiet] <id>` | The full object ID named by one argument (B35 to B38). |
| `--short[=<n>]` | With `--verify` or an ID: the shortest unique abbreviation, at least `n` (default 7) hex digits. |
| `--end-of-options` | Later arguments are not options. |

The repository is needed for every option above: outside one, each fails with "not a repository" (B8), exit 128.
Argument parsing of `rev-parse` itself is not the standard one (cli.md): an argument it does not know is printed back
as it is (`rev-parse --bogus` prints `--bogus`), and `-h` prints the usage to standard error with exit 129.

**Deferred** (later milestones; listed so nothing is lost): revision syntax beyond object IDs (`HEAD`, ref names,
`^`, `~`, `@{...}`, `:path`, ranges: M2 for refs, M4 for the rest); `--symbolic`, `--symbolic-full-name`,
`--abbrev-ref`, `--all`, `--branches` and the other ref listings (M2); `--parseopt`, `--sq-quote`, `--sq`,
`--local-env-vars` and `--git-path` (M2: `M2/revisions.md` specifies them and owns `--git-path`); `--resolve-git-dir`
and `--shared-index-path` (M2, `M2/revisions.md`); `--since`, `--until` (M4). Until its milestone, each deferred option
is refused with E00026 (cli.md B33a), exit 128, rather than printed back as an unknown argument.

### 2.5 Sessions from the reference

Locations from a subdirectory of a work tree:

```text
$ cd /w/repo/sub
$ git rev-parse --git-dir --git-common-dir --show-toplevel --is-inside-work-tree \
    --is-bare-repository --show-prefix --show-cdup --absolute-git-dir --is-shallow-repository \
    --show-object-format --is-inside-git-dir
/w/repo/.git
../.git
/w/repo
true
false
sub/
../
/w/repo/.git
false
sha1
false
```

From inside the git directory and from a bare repository (standard output is written at exit, so the error comes
first when both go to one file):

```text
$ cd /w/repo/.git/refs
$ git rev-parse --show-prefix --show-cdup
                                  (one empty line, then nothing)
$ git rev-parse --show-toplevel
fatal: this operation must be run in a work tree       (exit 128)
$ cd /w/bare.git
$ git rev-parse --git-dir --is-bare-repository --is-inside-work-tree
.
true
false
```

Outside any repository:

```text
$ GIT_CEILING_DIRECTORIES=/w git -C /w/norepo rev-parse --git-dir
fatal: not a git repository (or any of the parent directories): .git       (exit 128)
$ git -C /tmp/norepo rev-parse --git-dir
fatal: not a git repository (or any parent up to mount point /)
Stopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).       (exit 128)
```

`init`:

```text
$ git init repo
Initialized empty Git repository in /w/repo/.git/
$ git init repo
Reinitialized existing Git repository in /w/repo/.git/
$ git init --bare bare.git
Initialized empty Git repository in /w/bare.git/
$ git init --separate-git-dir real wt
Initialized empty Git repository in /w/real/
$ cat wt/.git
gitdir: /w/real
$ git init -b a..b bad                                   (exit 128)
$ git init --object-format=md5 md5                      (exit 128)
$ git init one two                                      (usage, exit 129)
$ git init --object-format=sha256 s; git init --object-format=sha1 s
Initialized empty Git repository in /w/s/.git/
                                                        (second: exit 128, a different hash)
```

## 3. Formats

### 3.1 The `.git` file (a link to a git directory)

```text
gitfile   = "gitdir: " path *( CR / LF )
path      = 1*OCTET            ; everything after "gitdir: ", up to the trailing CR and LF characters
```

- Only trailing CR and LF bytes are removed. Spaces are kept, at either end; a newline in the middle stays in the path
  (and so the path will not exist).
- A relative path is relative to the directory holding the `.git` file. An absolute one is used as it is.
- `init` writes `gitdir: <absolute path>` and one LF.
- A file that does not start with `gitdir: `, or is empty, or is larger than 1 MiB, is not a valid link (E00102).

### 3.2 `HEAD`, as far as discovery reads it

Either a symbolic link whose target starts with `refs/`, or a regular file holding one of:

```text
head      = symref / detached
symref    = "ref:" *( SP / HTAB ) "refs/" 1*VCHAR *( CR / LF )
detached  = ( 40HEXDIG / 64HEXDIG ) *( CR / LF )
```

### 3.3 `commondir`

In a linked work tree's git directory, a file `commondir` holds one path (relative to that git directory, or
absolute) and a LF: the common directory, where objects, refs other than per-work-tree ones, and the config live.

### 3.4 The config `init` writes

Keys are written in this order, under `[core]`, then `[extensions]` when needed. Tabs indent the keys, as the reference
does, because other tools edit these files and the differential tests compare them byte for byte.

| Key | Written when | Value |
|---|---|---|
| `core.repositoryformatversion` | always | `1` if any extension is written, else `0` |
| `core.filemode` | always | `true` if the file system keeps the executable bit (probed), else `false` |
| `core.bare` | always | `true` or `false` |
| `core.logallrefupdates` | not bare | `true` |
| `core.symlinks` | the file system cannot make symbolic links (probed) | `false` |
| `core.ignorecase` | the file system folds case (probed) | `true` |
| `core.worktree` | `GIT_WORK_TREE` (or `--work-tree`) was given with `GIT_DIR`, and differs from the git directory's parent | the absolute work tree |
| `core.sharedrepository` | `--shared` other than `false`/`umask` | `1` for group, `2` for all, or the octal mode as four digits (`0640`) |
| `extensions.objectformat` | the format is SHA-256 | `sha256` |

A template's own `config`, if any, is copied first and these keys are set in it (B27).

### 3.5 The new repository's layout

| Path (under the git directory) | Kind | Made |
|---|---|---|
| `HEAD` | file | always: `ref: refs/heads/<initial branch>` and LF |
| `config` | file | always (3.4) |
| `objects/` | directory | always |
| `objects/info/` | directory | always |
| `objects/pack/` | directory | always |
| `refs/` | directory | always |
| `refs/heads/` | directory | always |
| `refs/tags/` | directory | always |
| `hooks/` | directory | from the template |
| `info/` | directory | from the template |
| `info/exclude` | file | from the template |

Our built-in template (decided by the user: minimal, as drafted) is:

- `hooks/`, empty: no sample hooks;
- `info/exclude`, holding two comment lines of our own:

```text
# Patterns of untracked files to ignore in this repository only, one per line.
# Unlike .gitignore, this file is not committed. Lines starting with # are comments.
```

No `description` and no `branches/` are made. The reference makes both, and fourteen sample hooks; the `init`
differential tests list those files as expected differences.

### 3.6 `GIT_CEILING_DIRECTORIES`

```text
ceilings  = entry *( ":" entry )
entry     = "" / path
```

Entries that are not absolute are ignored. Before the first empty entry, each entry is resolved through symbolic links
before comparison; entries after an empty entry are compared as written (so a slow network mount need not be
resolved). Trailing slashes are ignored.

## 4. Behaviour rules

### Discovery

**B1 (order of settings).** Given the global options and the environment, when a command starts, then the settings
are taken in this order of strength: `--git-dir` (which sets `GIT_DIR`), then `GIT_DIR`; `--work-tree` (which sets
`GIT_WORK_TREE`), then `GIT_WORK_TREE`; `--bare`, which sets `GIT_DIR` to the current directory and says "no work
tree". `-C` changes directory before any of this, and relative values are taken from where `-C` left us.

**B2 (named git directory).** Given `GIT_DIR`, when a command needs a repository, then that directory (or, if it is a
`.git` file, the directory it links to) must pass the repository check (B4), else E00101 naming the path as given;
no walking up happens.

**B3 (walking up).** Given no `GIT_DIR`, when a command needs a repository, then starting at the current directory,
each directory `D` is examined in turn:

1. if `D/.git` is a directory that passes the repository check, it is the git directory, and `D` is the work tree's
   top (unless B6 says otherwise);
2. if `D/.git` is a file, it must be a valid link (3.1), else E00102 (and the walk stops there); the directory it
   names must pass the check, else E00101 naming the resolved path; then as in 1;
3. if `D` itself passes the repository check, `D` is the git directory, with no work tree (a bare repository, or
   the inside of a `.git` directory), subject to B14;
4. otherwise move to the parent of `D`, unless B5 or B7 stops the walk.

A `.git` directory that fails the check is skipped, not an error, and the walk goes on upward.

**B4 (repository check).** Given a directory, then it is a repository when all hold: `HEAD` is as in 3.2; there is
an `objects` directory (or `GIT_OBJECT_DIRECTORY` names one); there is a `refs` directory. In a linked work tree's git
directory, `objects` and `refs` are looked for in the common directory named by `commondir` (3.3).

**B5 (ceilings).** Given `GIT_CEILING_DIRECTORIES`, then the walk never moves into a directory that is a ceiling or
above one; the current directory itself is always examined, even when it is a ceiling.

**B6 (work tree).** Given a git directory, then the work tree is, in order: `GIT_WORK_TREE` if set; else
`core.worktree` (relative to the git directory) if set; else none if `core.bare` is true; else, when the git directory
came from `GIT_DIR`, the current directory; else, when it was found as `D/.git` (directory or link), `D`; else (found
in B3.3) none. `GIT_WORK_TREE` without a git directory named or found is E00114 for `init`, and for other commands
applies to the discovered repository.

**B7 (filesystem boundary).** Given `GIT_DISCOVERY_ACROSS_FILESYSTEM` is not true, then the walk stops before moving
into a parent on another device; the error (E00100) then says that it stopped at a filesystem boundary and names the
variable that would let it go on.

**B8 (no repository).** Given the walk ends without a repository, when the command needs one, then E00100, exit 128.
Commands that can run outside a repository (`init`, `clone`, `version`, `help`, `config --global`, `hash-object`
without `-w`, `-h` of every command) carry on without one.

**B9 (prefix).** Given a work tree, then the prefix is the current directory relative to the work tree's top, with a
trailing `/`, or empty at the top. When the current directory is outside the work tree (for example, inside the git
directory, or `GIT_WORK_TREE` names a directory elsewhere), the prefix is empty and `--is-inside-work-tree` is false.

**B10 (moving to the top).** Given a work tree, when a command runs, then it works from the top of the work tree and
keeps the prefix; paths it prints are relative to the original directory where the command's own spec says so.

**B11 (linked work trees).** Given a git directory with a `commondir` file, then the common directory is the one it
names; config, objects and shared refs are read from there, and the per-work-tree config (`config.worktree` in the
git directory) is read too when `extensions.worktreeConfig` is true (B20).

### Safety

**B12 (someone else's repository).** Given a repository found by discovery or named by `GIT_DIR`, when the directory
checked is not owned by the effective user (and, for root, not by the user `SUDO_UID` names either), then the
repository is refused (E00103, exit 128), and nothing from its config is read or run, unless protected config lists it
in `safe.directory`. The directory checked is the work tree's top when there is a work tree, else the git directory;
for a `.git` link, the link's directory and the linked git directory are both checked.
`safe.directory` is a multi-valued key:

- `*` allows every repository;
- a value ending in `/*` allows every repository below that directory (the prefix must end at a `/`: `/w/re*` does not
  match `/w/repo`, `/w/*` does);
- any other value allows the one directory it names, compared after normalising (`.` and `..` removed, a trailing `/`
  ignored); a leading `~/` is the home directory; a relative value is taken from the current directory;
- an empty value forgets every value before it.
The repository's own `safe.directory` counts for nothing. A repository named outright by `GIT_DIR` or `--git-dir` is
not checked: naming it is the user's choice (the reference does the same; decided by the user). Our message gives, as a
hint, the `git config --global --add safe.directory <path>` command that would allow it.

```text
$ GIT_TEST_ASSUME_DIFFERENT_OWNER=1 git -C /w/repo rev-parse --git-dir
fatal: detected dubious ownership in repository at '/w/repo'        (and the command to allow it; exit 128)
$ GIT_TEST_ASSUME_DIFFERENT_OWNER=1 git -C /w/repo -c safe.directory='/w/*' rev-parse --git-dir
.git
$ GIT_TEST_ASSUME_DIFFERENT_OWNER=1 git -C /w/repo -c safe.directory='*' -c safe.directory= rev-parse --git-dir
                                                                      (refused again: exit 128)
$ GIT_TEST_ASSUME_DIFFERENT_OWNER=1 GIT_DIR=. git -C /w/bare.git rev-parse --git-dir
.
```

**B13 (test owner).** Given `GIT_TEST_ASSUME_DIFFERENT_OWNER` is true, then B12 treats every directory as someone
else's. The differential tests use it on both sides.

**B14 (bare repositories found by being there).** Given protected config sets `safe.bareRepository` to `explicit`,
when the walk reaches B3.3 (the current directory, or a parent, is itself a git directory), then the repository is
refused (E00104) unless it is a directory named `.git`, or the git directory of a linked work tree (inside some
`.git/worktrees/`). `GIT_DIR` and `--git-dir` are explicit and always allowed. Values: `all` (default) and `explicit`;
another value is E00105 when the value is first needed (so it does not fail commands that never reach B3.3). The
repository's own setting counts for nothing.

**B15 (what a refused repository may still do).** Given a repository refused by B12 or B14, then commands that can run
outside a repository behave as if there were none, except that `init` in such a directory still reinitialises it (as
the reference does), and `config --list` without a scope lists only protected config.

### Format

**B16 (format version).** Given the repository config, then `core.repositoryFormatVersion` (default 0) must be a
number no greater than 1; a negative number is taken as 0, a larger number is E00106, a value that is not a number is
E00116. These are checked when the repository is set up, before any command reads anything else from it.

**B17 (extensions in version 1).** Given version 1, then every key under `extensions` must be one we know, else
E00107 listing every unknown one (one per line). Known: `noop`, `noop-v1`, `objectFormat`, `compatObjectFormat`
(M7), `refStorage`, `worktreeConfig`, `preciousObjects`. Names compare without regard to case.

**B18 (extensions in version 0).** Given version 0, then unknown extensions are ignored (version 0 predates them), the
version-0 ones (`noop`, `worktreeConfig`, `preciousObjects`) are honoured, and any version-1-only one (`noop-v1`,
`objectFormat`, `compatObjectFormat`, `refStorage`) is E00108, listing them.

**B19 (extension values).** Given `extensions.objectFormat`, then it is `sha1` or `sha256` (else E00109); the last
value wins. Given `extensions.refStorage`, then `files` is accepted, `reftable` is refused with E00110 (we have dropped
reftable), and anything else is E00109. Given `extensions.partialClone` (a dropped feature), then the repository is
refused with E00111, in either version: its objects may be missing, and we cannot fetch them.

**B20 (`worktreeConfig`).** Given `extensions.worktreeConfig` true, then each work tree's `config.worktree` (in its
git directory; for the main work tree, in the common directory) is read after the repository config, and is part of
the repository scope for every key, including `core.bare` and `core.worktree`.

**B21 (bare and worktree together).** Given `core.bare` true and `core.worktree` set, then a warning (W00115) is
printed and the repository is bare.

### `init`

**B22 (where).** Given `init [<directory>]`, then the git directory is `<directory>/.git`, or `<directory>` itself
with `--bare`; without `<directory>`, the current directory is used. With `GIT_DIR` set, the git directory is
`GIT_DIR`, and it is bare unless its last component is `.git` or `GIT_WORK_TREE` is set (`GIT_DIR=foo.git git init`
makes a bare repository).

**B23 (making the directories).** Given the target does not exist, then it is made with its parents. Failure to make a
directory, or a file in the way, is E00308 naming the path and the system's reason.

**B24 (reinitialising).** Given the git directory is already a repository, then `init` keeps everything there, makes
what is missing, copies template files that do not exist yet (never overwriting), applies `--shared` if given, and
prints `Reinitialized existing ...`. `-b` and `init.defaultBranch` do not move `HEAD` on reinitialising. An
`--object-format` that differs from the repository's is E00302; `GIT_DEFAULT_HASH` and `init.defaultObjectFormat` are
ignored on reinitialising.

**B25 (object format).** Given a new repository, then the format is the first of: `--object-format`;
`GIT_DEFAULT_HASH`; `init.defaultObjectFormat`; the built-in default. The built-in default is SHA-256 (the plan:
local repositories are SHA-256 from the start). An unknown name in the option or the variable is E00301; in the
config key it is a warning (W00301) and the key is ignored. The differential harness sets `GIT_DEFAULT_HASH=sha1` on
our side in SHA-1 mode, so scenarios that run `init` line up with the reference; the reference's own test scripts
set `GIT_DEFAULT_HASH` themselves.

**B26 (initial branch).** Given a new repository, then the initial branch is the first of: `-b`/`--initial-branch`
(the last one given wins); `init.defaultBranch` (template config included); `GIT_TEST_DEFAULT_INITIAL_BRANCH_NAME`
when not empty; `main` (decided by the user; the reference's built-in default is `master`). The name must be a valid
branch name (the refs spec, M2), else E00300, whichever source gave it. No hint about the default name is printed.

- The test variable exists because the reference's own test scripts set it (to `master`, or to `main` in some) and
  expect `init` to obey it; the differential harness sets it to `master` on our side, so scenarios that run `init`
  without `-b` line up. Tests that care about the name otherwise set `init.defaultBranch` explicitly.
- Deliberate difference: at the reference the variable beats `init.defaultBranch`; ours ranks below it, so that it
  only stands in for the built-in default. The reference's scripts that set `init.defaultBranch` clear the variable
  first, so they see no difference.

**B27 (templates).** Given a new or reinitialised repository, then the template directory is the first of:
`--template=<dir>`; `GIT_TEMPLATE_DIR`; `init.templateDir`; the built-in template (3.5). An empty value means no
template at all (then `hooks/` and `info/` are not made). A named directory that does not exist gives a warning
(W00309) and no template. Copying: every file and directory under the template is copied, keeping the executable
bit, except the template's `config`, which is read first and becomes the base of the new config. Symbolic links in
the template are copied as links.

**B28 (`--separate-git-dir <dir>`).** Given it, then the git directory is `<dir>` and the work tree's `.git` is a
link file (3.1) to its absolute path. When the work tree already has a `.git` directory, it is moved to `<dir>`
(E00306 if that fails, for example when `<dir>` is not empty); when it already has a `.git` link, the directory it
names is moved, and the link rewritten. With `--bare`, or with a bare `GIT_DIR`, it is E00305. A `<dir>` whose parent
does not exist is E00307.

**B29 (`--shared[=<value>]`).** Given it, then `core.sharedRepository` is written (3.4) and every directory and file
`init` makes gets the permissions below. Values (case does not matter): no value, `group`, `true`, `1` mean group;
`all`, `world`, `everybody`, `2` mean all; `umask`, `false`, `0` mean the umask's (nothing written); an octal number
`0xxx` is an exact mode for files. Anything else, and an octal mode that does not give the owner read and write, is
E00303 (E00304 for the latter). Permissions:

- group: files get the umask's permissions plus group read and write; directories add group search and the
  set-group-ID bit;
- all: as group, plus read for others (search for directories);
- an octal mode: files get exactly that mode; directories get it plus search wherever it has read, and the
  set-group-ID bit;
- executable files (hooks) get execute wherever they get read.

The same rule applies afterwards to everything any command writes in a repository with `core.sharedRepository` set,
read when the first write happens (a bad value is E00303 then, and only then).

**B30 (`-q`).** Given `-q`, then the success line is not printed. Warnings and errors still are.

**B31 (`--ref-format=<format>`).** Given `files`, then nothing changes; `reftable` is E00110; another value is E00310.
The same for `GIT_DEFAULT_REF_FORMAT` and `init.defaultRefFormat`.

**B32 (probing the file system).** Given a new repository, then `init` finds out, by making and removing small files
in the new git directory, whether the executable bit is kept, whether symbolic links can be made, and whether names
fold case, and writes 3.4's keys. On reinitialising, `core.filemode` is probed again; the others are left as they are.

### `rev-parse`

**B33 (one repository, many answers).** Given several options, then each is answered in order, one line each, and a
failure stops the command there (exit 128) with the earlier lines still printed.

**B34 (work tree needed).** Given `--show-toplevel` with no work tree, then E00112, exit 128.

**B35 (`--verify`).** Given `--verify`, then exactly one non-option argument must follow, else E00200, exit 128. The
argument is an object name: in M1, a full hex ID of the repository's format (40 or 64 digits), or an abbreviation of 4
or more hex digits. Case does not matter; the output is lower case.

**B36 (full IDs).** Given a full hex ID, then it is printed without checking that the object exists (the reference
does the same; the all-zero ID is printed too). A hex string longer than an ID, or of the wrong length for the format
and not an abbreviation, does not name an object.

**B37 (abbreviations).** Given 4 or more hex digits, then the object store is asked for the objects whose IDs start
with them. One match: its full ID is printed. None: it does not name an object. Several: an error (E01011, `objects.md`
B8) names the abbreviation, and hint lines list each candidate as its shortest unique abbreviation and type, sorted by
ID; then the argument does not name an object. Fewer than 4 digits never name an object.

**B38 (failure).** Given `--verify` and an argument that does not name an object, then E00200 and exit 128; with `-q`
or `--quiet`, nothing at all is printed and the exit is 1.

**B39 (without `--verify`).** Given an argument that is not an option and does not name an object, then if a file of
that name exists in the work tree, the name is printed back as it is; otherwise E00202 (exit 128), after printing the
lines before it. After `--`, every argument is printed back as a path. With `<arg> --` and `<arg>` not naming an object,
E00203.

**B40 (`--show-object-format`).** Given the option, then it prints the repository's format; the mode, if given, must
be `storage`, `input` or `output`, else E00204.

## 5. Edge cases and hostile input

- **A `.git` file with a huge size:** over 1 MiB is invalid (E00102); it is never read whole.
- **A `.git` file linking to itself, or to another `.git` file:** the target must be a directory passing B4; a link to
  a link is not followed (E00101).
- **`HEAD` pointing outside `refs/`** (`ref: other/x`) or holding garbage: the directory is not a repository; the walk
  goes on upward.
- **`HEAD` as a symbolic link** to something under `refs/`: accepted; to anything else: not a repository.
- **A `.git` directory that is empty, or lacks `objects` or `refs`:** skipped (B3), the walk goes on.
- **Paths that are not UTF-8:** directory names, `GIT_DIR`, `GIT_WORK_TREE`, `.git` link contents and ceilings are
  byte strings; they are never converted, and `rev-parse` prints them byte for byte.
- **A current directory that has been removed:** E00113 (cannot access the current directory), exit 128.
- **Symbolic links in the current directory's path:** the work tree's top and prefix are computed on the resolved
  path; `--show-toplevel` prints the resolved path.
- **A repository at the root of the file system** (`/` as the work tree): the prefix is the whole path without the
  leading `/`, and `--show-cdup` counts its levels.
- **Someone else's repository with config that would run programs** (`core.pager`, `core.fsmonitor`,
  `core.sshCommand`, `diff.external`, aliases, includes): refused before its config is read; nothing it names runs.
- **An embedded bare repository** (for example, in a cloned project's files) with `safe.bareRepository` set in its own
  config: the own setting is ignored; only protected config counts.
- **`init` over a file:** E00308.
- **`init --separate-git-dir` to a non-empty directory:** E00306; the original stays where it was.
- **`core.repositoryFormatVersion` set to a huge number or to text:** E00106 or E00116; never an overflow.
- **Several `extensions.objectFormat` values:** the last wins (as for any single-valued key).
- **An abbreviation that matches thousands of objects:** the candidate list is printed in full, sorted; no limit is
  imposed (the reference imposes none).

## 6. Messages and exit codes

All messages follow cli.md's conventions (`error[E00123]: ...`, exit 128 unless said otherwise). Standard output of
`init` and `rev-parse` keeps the reference form exactly.

| Code | When | Exit |
|---|---|---|
| E00100 | No repository found from here (with a second line when stopped at a filesystem boundary) | 128 |
| E00101 | The named or linked git directory is not a repository | 128 |
| E00102 | A `.git` file is not a valid link | 128 |
| E00103 | The repository belongs to someone else (with a hint giving the `safe.directory` command) | 128 |
| E00104 | A bare repository found by being there, with `safe.bareRepository=explicit` | 128 |
| E00105 | `safe.bareRepository` has a value we do not know | 128 |
| E00106 | The repository format version is newer than we support | 128 |
| E00107 | Unknown repository extensions (listed) | 128 |
| E00108 | Version-1 extensions in a version-0 repository (listed) | 128 |
| E00109 | An extension has a value we do not know | 128 |
| E00110 | The repository stores refs as reftable, which we do not support | 128 |
| E00111 | The repository is a partial clone, which we do not support | 128 |
| E00112 | The command needs a work tree and there is none | 128 |
| E00113 | The work tree or the current directory cannot be reached | 128 |
| E00114 | A work tree was named without a git directory | 128 |
| W00115 | Warning: `core.bare` and `core.worktree` are both set; treated as bare | (none) |
| E00116 | `core.repositoryFormatVersion` is not a number | 128 |
| E00200 | `rev-parse --verify`: not exactly one object named | 128 |
| E00201 | Withdrawn before publication: a duplicate of `objects.md`'s E01011, which B37 uses | |
| E00202 | An argument is neither an object nor a file in the work tree | 128 |
| E00203 | An argument before `--` does not name an object | 128 |
| E00204 | `--show-object-format` with a mode we do not know | 128 |
| E00300 | The initial branch name is not a valid branch name | 128 |
| E00301, W00301 | The object format named is not one we know (W00301 when it comes from config) | 128 (none for W00301) |
| E00302 | Reinitialising with a different object format | 128 |
| E00303 | A shared-repository value we do not understand | 128 |
| E00304 | A shared-repository mode that denies the owner read or write | 128 |
| E00305 | `--separate-git-dir` with a bare repository | 128 |
| E00306 | The existing git directory could not be moved | 128 |
| E00307 | The separate git directory's parent does not exist | 128 |
| E00308 | A directory or file of the new repository could not be made | 128 |
| W00309 | Warning: the template directory does not exist | (none) |
| E00310 | A ref storage format we do not know | 128 |

Usage errors of `init` (two directories, unknown options) are cli.md's codes, with exit 129. `rev-parse --verify -q`
exits 1 and prints nothing.

## 7. Seams

- **S002 Object hash:** names the formats (`sha1`, `sha256`) and the ID lengths.
- **S008 Durable writes:** `init` writes `HEAD`, `config`, the `.git` link and template files through it.
- **S009 Object store:** answers "which objects start with these hex digits?" for B37.
- **S048 Work-tree filesystem:** B32's probes (executable bit, symbolic links, case folding) ask it, so tests can run
  `init` on a filesystem without links or with folded case.

Ownership (B12) is read from the file system's metadata; it is not a seam, and tests use B13's variable.

## 8. Tests

### Differential (imported with `#[ignore = "M1"]`)

| Test | What it covers here | Notes |
|---|---|---|
| `init` | B22 to B27, B30, usage errors | Expected differences: our template (3.5), our `-h` text, no default-branch hint. The built-in object format and branch line up because the harness sets `GIT_DEFAULT_HASH=sha1` and `GIT_TEST_DEFAULT_INITIAL_BRANCH_NAME=master` on our side in SHA-1 mode (B25, B26) |
| `init_shared` | B29, and permissions of later writes | Its later steps need `add`, `commit`, `tag`, `repack` (M2 to M5) |
| `shared_repository_config` | B29's lazy read | Needs `add` and `commit` (M2, M5) |
| `init_separate_git_dir` | B22, B28, `GIT_DIR` and `GIT_WORK_TREE` with `init` | Needs `status --porcelain` (M5) for some steps |
| `hostile::someone_elses_repository_is_not_used` | B12, B13, B15 | Many commands from later milestones; the `rev-parse` and `safe.directory` grid is M1 |
| `hostile::embedded_bare_repository_is_not_used` | B3.3, B14 | Needs `worktree add` in setup only (oracle) |

### git's scripts in scope (`t/`), by name

`t0001-init`, `t0002-gitfile`, `t0033-safe-directory`, `t0034-root-safe-directory`, `t0035-safe-bare-repository`,
`t0050-filesystem` (the `init` probes), `t0056-git-C`, `t1301-shared-repo`, `t1302-repo-version`,
`t1500-rev-parse`, `t1501-work-tree`, `t1503-rev-parse-verify`, `t1504-ceiling-dirs`, `t1506-rev-parse-diagnosis`
(the ID parts), `t1509-root-work-tree`, `t1510-repo-setup`, `t1512-rev-parse-disambiguation` (abbreviated IDs only;
the rest is M4), `t1513-rev-parse-prefix`, `t1515-rev-parse-outside-repo`, `t1517-outside-repo`. Revision syntax in
`t1500`, `t1503` and `t1506` waits for M2 and M4.

### Unit tests

- B3's walk over a table of layouts (`.git` directory, link, bare, nested, invalid `HEAD`), each with its expected git
  directory, work tree and prefix.
- B5's ceilings: relative entries ignored, the empty entry, trailing slashes, the current directory as a ceiling.
- B12's `safe.directory` matching over the values in the hostile test.
- B16 to B19 over every combination of version and extension in the tables above.
- 3.1's parser: CR LF, spaces kept, missing prefix, empty, over the size limit.
- B29's permission arithmetic for every value and umasks 022, 027 and 077.

### Fuzzer seeds

- `.git` link files: random bytes after `gitdir: `, embedded NUL and newlines, very long paths.
- `HEAD` contents for B4.
- Config files with random `extensions.*` keys and values, and random version values.

## 9. Deliberately left out

- **reftable:** dropped by the plan; refused with E00110.
- **Partial clone:** dropped; refused with E00111.
- **Sample hooks and `description`:** our template is our own (3.5).
- **The default-branch hint** the reference prints on every `init`: not printed.
- **`GIT_TEST_*` variables other than B13's and B26's:** not read.
- **Windows ownership rules** (administrators group): not in scope for now.

## 10. Open questions

None. Closed by the user:

- **Q1, the template:** minimal, as drafted: an empty `hooks/` and our own two-line `info/exclude` (3.5).
- **Q2, the built-in object format:** SHA-256; the harness sets `GIT_DEFAULT_HASH=sha1` on our side in SHA-1 mode
  (B25).
- **Q3, the built-in initial branch:** `main` when `init.defaultBranch` is not set (B26).
- **Q4, someone else's repository named by `GIT_DIR`:** accepted, as the reference does (B12).

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. This spec's block is E00100 to E00399 (W codes share
it): discovery and format E00100 to E00199, `rev-parse` E00200 to E00299, `init` E00300 to E00399. Free in the block:
E00117 to E00199, E00205 to E00299, E00311 to E00399. The codes are those of section 6.
