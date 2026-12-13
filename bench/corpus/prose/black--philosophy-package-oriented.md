# Package-Oriented Programming

"Don't repeat yourself", taken to its logical extent: once you have written a unit that does one thing (parses a phone
number, wraps a SKU, talks to one provider), never write it again. When a second project wants it, it becomes a
package of its own (a jar, a crate, whatever the language ships), and every project thereafter references it. Code
that is one project's business alone stays in that project.

A copied unit is two units from the day it is copied. The bug fixed in one lives on in the other, and the [test case
that bug became](every-bug-a-test.md) is a case the copy never gets. The same holds inside one project: the
second test pseudo for a filesystem, or the second table of the same codes, is a copy like any other.

- **Write it self-contained from the start.** Where you first need it, it lives in its host project, but with no ties
  to it: its [dependencies passed in](../conventions/design/constructor-injection.md), its tests beside it. Then
  moving it out is a move, not a rewrite.
- **The second project is the signal.** Before that, a package is a release process with one customer. At that moment,
  the thing not to do is copy it across.
- **One cognizable unit per package.** Small enough to be named for what it is. `TypedString` is a package holding one
  empty interface, so a library can implement it without pulling in anything else. A `commons` or `utils` package is
  the [junk drawer](../conventions/values/magic-strings.md) again, and everything comes to depend on it.
- **A package is a promise.** What it makes public, every project that references it compiles against. Keep that
  [small](../conventions/design/restrictive-defaults.md), and version it.

## When a copy is accepted

Performance decides. If dropping the shared unit for a copy of its own gives a hot path the extra 1-2% you badly
need, keep the copy: this doesn't apply there. Say in a comment what it duplicates, so the next fix reaches both.

## Other people's code

A library that already does the job saves the writing, and binds you to its shape, its releases, and whatever it
brings with it. How far to bind yourself to their code, against writing your own small unit, is [your
call](judgement.md). Two things weigh on it:

- **A library that doesn't parcel out its own units is a poor one to build on.** If it hands you bare strings where a
  [typed string](../conventions/values/typed-strings.md) belongs, it doesn't hold the principle you are importing it
  to serve.
- **"They already wrote it" counts for less than it did.** An assistant writes a small unit in seconds. The writing
  was never the scarce part: what a package gives you is one place where the unit lives, with its fixes and its
  tests.
