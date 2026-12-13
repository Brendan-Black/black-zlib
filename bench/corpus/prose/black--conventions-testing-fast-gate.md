# The merge gate stays fast

The suite that gates a merge is fast enough that people run it before every push without thinking about it. There is
no number. When people start skipping it, or pushing to let CI find out, it is too slow, because a suite that gets run
less protects less. A slow test earns its time or leaves the gate.

- **Start heavy things once.** A database container per suite, not per test, with each test's state isolated inside it
  ([tests are self-contained](self-contained.md) says how).
- **Test at the cheapest level.** Most checks belong on a type, in microseconds ([test each behaviour
  once](once.md)); a few go through the running app.
- **Wait for events.** A sleep costs its full length every run, and still races.
- **A slow test earns its time.** If it catches something nothing cheaper can, it stays. If it can't, it moves out of
  the gate beside the smoke tests, which run on their own schedule, or it goes.

Speed is one reason to cut [a test that checks nothing](substantive.md): it costs run time on every push and buys
nothing for it.
