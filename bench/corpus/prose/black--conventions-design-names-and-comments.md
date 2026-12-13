# Names say what; comments say why

Name a thing for what it is or does, well enough that the code reads without a comment. Keep comments for what the
code can't say: why it is this way, what was tried, what would break.

- **A name is the first documentation, and often the only one read.** `remainingAttempts`, not `n`; `Sku`, not
  `String` ([make the type say it](../../philosophy/make-the-type-say-it.md)). A short name is fine in a short scope.
- **One word per concept.** If it is a *customer* here, it is not a *client* next door ([follow the code you are
  in](../../philosophy/consistency.md)).
- **A comment that repeats the code goes stale the first time the code changes.** `// increment the counter` says
  nothing; `// the provider counts from 1` saves someone an afternoon.
- **Say where it came from.** A workaround links the bug it works around; a regression case says who found it ([every
  bug becomes one more test case](../../philosophy/every-bug-a-test.md)).
