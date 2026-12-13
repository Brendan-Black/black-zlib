# Internal services run for real, external get a pseudo

[Internal services](../../definitions/internal-service.md) run for real, in a container the test starts; external ones
get a [pseudo](pseudos.md). An internal service that isn't practical to run (too heavy, or dragging half the fleet in
behind it) gets a pseudo too.
