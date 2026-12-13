# Measure elapsed time with a monotonic clock

Cache ages, timeouts, rate limits, and durations are measured with a monotonic source, not the wall clock. An age that
must survive a restart or be compared across machines has only the wall clock: store the timestamp, and allow for the
jump.

A wall clock jumps: the network corrects it, an operator sets it, a machine wakes from sleep. A timeout computed from
a clock that steps back an hour doesn't fire for an hour; a cache entry stamped before a step forward expires at once.
A monotonic source only counts forward, which is all elapsed time needs.

Put it behind the same injected interface as the wall clock ([pass dependencies
in](../../conventions/design/constructor-injection.md)), so a test can advance it without changing what the code
measures ([self-contained](../../conventions/testing/self-contained.md)).
