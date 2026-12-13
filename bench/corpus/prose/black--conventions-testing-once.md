# Test each behaviour once, at the cheapest level that shows it

Each behaviour gets one test, at the lowest level where it can be seen. A shape rule belongs in a test of the type;
wiring belongs in one test through the running app. A behaviour that only appears when parts are put together is
tested where they are put together.

The same check at three levels is three things to update when it changes, and three times the run time, for one
answer.

- **A `Sku`'s format is tested on `Sku`.** Its constructor sees every input directly and runs in microseconds. The
  handler that takes a SKU in a request needs one test that a bad one comes back as a 400, not a rerun of every bad
  format through the network.
- **Wiring is tested once, through the app.** One request that reaches the database and back shows the pieces are
  connected. It doesn't need repeating for every rule the pieces apply.
- **What only exists together is tested together.** A transaction spanning two repositories, a retry around a real
  connection, an ordering between services: a unit test can't see these, so the larger test is the cheapest one that
  shows them.

A new input is a row in an existing case list, not a new test function with its own setup ([every bug becomes one more
test case](../../philosophy/every-bug-a-test.md)). Cheap levels also keep [the merge gate fast](fast-gate.md).
