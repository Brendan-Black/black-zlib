# If you can't test it, fix it

If the only way to test some code is against something already live (a shared staging database, a colleague's service,
a third-party sandbox), the problem is the code, not the test.

> "If I can't read it, it's wrong." - Linda Streeper (my mother, commenting on my handwriting when I needed homework help as a child)

Before asking whether the logic is any good, ask how you got here in the first place.

It usually happens when dependencies are welded in: a client constructed inside a function, a static singleton, a
connection string read from a global. The fix is a [seam](../conventions/design/seams.md) and
[passing dependencies in](../conventions/design/constructor-injection.md).
