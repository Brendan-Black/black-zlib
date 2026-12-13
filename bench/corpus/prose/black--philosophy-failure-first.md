# Error-Oriented Programming

Design the failure path as a first-class concern, not as the `catch` block you fill in at the end.

> Failure is ALWAYS an option. (Credit: Mythbusters)

The success path runs thousands of times a day; if it's wrong, someone notices by lunch. The failure path runs rarely,
usually under load, and often for the first time in production.

> "Failing properly is arguably more important than succeeding properly." - Brendan Black

A loud failure costs a retry and a bug report. A quiet wrong answer (a swallowed error, a default that shouldn't have
been returned, a half-written record) costs whatever was built on it before anyone noticed.

The rules that carry it out:

- [Fail early, fail loudly](../conventions/errors/fail-early.md): an invalid value is never constructed.
- [Expected outcomes go in the return type](../conventions/errors/expected-failures.md), where the caller has to
  handle them.
- [Don't swallow errors](../correctness/errors/dont-swallow.md): handle one, or let it through.
- [Leave nothing half-done](../correctness/errors/nothing-half-done.md), and [retry only what is safe to
  repeat](../conventions/errors/retries.md).
- [Log an error once, where it stops](../conventions/errors/where-errors-stop.md).
- [Test the failure path](../conventions/errors/test-the-failure-path.md): it is the path least likely to have run.
