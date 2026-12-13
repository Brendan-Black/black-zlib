# Test what you promise, not how you did it

A refactor that changes no behaviour should break no test. When one does, the test was pinning something nobody
promised. Test through the public surface, and assert on what a caller could see and rely on. An error code or a wire
format that callers depend on is a promise, and fair to pin.

- **Go through the front door.** Don't reach into private state, and don't widen a member's visibility so a test can
  see it ([least-visible by default](../design/restrictive-defaults.md)). If the behaviour can't be seen from outside,
  either nobody relies on it or the type is missing a [seam](../design/seams.md).
- **Don't pin exact message wording.** A human-readable message gets reworded. Assert on its code, its type, or the
  fields it carries ([errors the reader can't trace get a code](../errors/messages-for-callers.md)).
- **Don't compare string forms.** They are [debug output](../values/debug-strings.md), free to change.
- **Don't pin the order of an unordered collection.** Compare as a set, or sort first, unless the order is the promise.
- **Don't snapshot a whole output.** A snapshot of incidental detail (timestamps, field order, whitespace) fails on
  every change and gets re-recorded without reading. Assert on the fields that matter.

The same goes for calls between your own functions: which ones ran, in what order, is how, not what. [Pseudos are
strict and inspectable](pseudos.md) says where the line falls for requests that leave your system.

A test written this way survives the refactor it exists to make safe, and can still [fail for a reason you care
about](substantive.md).
