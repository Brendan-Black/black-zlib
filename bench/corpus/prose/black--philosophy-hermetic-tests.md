# Tests are hermetic, and worth having

Every test aims to be [hermetic](../definitions/hermetic.md): self-contained, so its result depends on your code and
nothing else, and substantive, so it can fail for a reason someone cares about. The tests you write are hermetic.
Most work happens in code you didn't start and can't control all of, so an inherited test that isn't gets improved
when you are in it and can, not in a sweep. Labelled smoke tests outside the merge gate stand apart.

A test is a cost. Someone reads it, runs it on every push, and updates it when the code changes. It has to buy
something for that: a bug caught, a promise held. Tests written overzealously buy little. They pin behaviour nobody
promised, so every refactor breaks a dozen of them, and they slow the suite until people stop running it. A suite
nobody runs protects nothing.

Calling a fully hermetic suite a hard rule would be foolish. A codebase gets there a test at a time, and what you can
do in the code in front of you is [your call](judgement.md).

The conventions beneath this:

- **[Tests are self-contained](../conventions/testing/self-contained.md).** The four properties that keep a result
  down to your code.
- **[A test can fail for a reason you care about](../conventions/testing/substantive.md).** If you can't name the bug
  that turns it red, it tests nothing.
- **[Test what you promise, not how you did it](../conventions/testing/promises.md).** A refactor that changes no
  behaviour breaks no test.
- **[Test each behaviour once, at the cheapest level that shows it](../conventions/testing/once.md).** One check, in
  one place, that runs fast.
- **[The merge gate stays fast](../conventions/testing/fast-gate.md).** Fast enough that people run it before every
  push without thinking about it.

How a test gets what it needs: [internal services run for real, external get a
pseudo](../conventions/testing/internal-external.md), and [pseudos are strict and
inspectable](../conventions/testing/pseudos.md).
