# Retry only what is safe to repeat

Retry an operation when doing it twice is the same as doing it once, and the failure is one that might pass: a
timeout, a dropped connection, a 503. Bound the attempts, wait longer between each, and let the last failure through
with its cause.

- **Safe to repeat.** A read is. A write is when it carries a key the receiver uses to recognise a repeat ([nothing
  half-done](../../correctness/errors/nothing-half-done.md)). A charge without one is not.
- **Might pass.** A rejected password or a malformed request fails the same way the fifth time. Retrying it only
  delays the error.
- **Bounded.** A retry loop with no limit is an outage that hides itself, and many callers retrying in step make worse
  the outage they are waiting out. Back off, with some randomness.
- **The last failure gets through.** Giving up quietly is a [swallow](../../correctness/errors/dont-swallow.md).
