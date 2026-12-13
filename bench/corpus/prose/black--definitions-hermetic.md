# Hermetic

A hermetic test is *self-contained* and *substantive*. Self-contained: it brings everything it needs, so its result
depends on your code and nothing else. Substantive: it can fail for a reason someone cares about.

A test that reads the staging database, or passes only after its neighbour ran, isn't self-contained. A test that
asserts a stand-in returned what the test told it to return isn't substantive: it passes whatever the code does.

What each half asks of a test: [tests are self-contained](../conventions/testing/self-contained.md) and [a test can fail
for a reason you care about](../conventions/testing/substantive.md). Why the guide aims for it:
[tests are hermetic, and worth having](../philosophy/hermetic-tests.md).
