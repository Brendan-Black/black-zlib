# Use your judgement; when you don't know, throw

This guide informs your judgement; it doesn't replace it. Where a rule doesn't fit the case in front of you, or two
rules pull apart, decide in situ, knowing which rule you are setting aside and why. Where you can't yet tell what the
right answer is, fail loudly: **"I don't know, throw."**

> "Only a Sith deals in absolutes." - Obi-Wan Kenobi

The rules say what usually works and where they usually stop. They can't see your code. Whether bad input is an
[outcome to return](../conventions/errors/expected-failures.md) or an [error to
throw](../conventions/errors/fail-early.md), whether an incoming [null](../conventions/values/nulls.md) becomes an
optional, a default, or a rejection: each depends on where your responsibility falls, and working that out is your
job.

Throw when you don't know, because a throw is the one choice that is cheap to revisit. It shows up the first time the
case occurs, with the cause still visible, and it can be relaxed into a failure type or a default once you understand
the case. A guessed default is a decision nobody knows was made ([error-oriented programming](failure-first.md)).

Judgement needs a reason of your own. "The code next door does it" is [consistency](consistency.md), which has its own
limits, and "it was quicker" is not a reason.
