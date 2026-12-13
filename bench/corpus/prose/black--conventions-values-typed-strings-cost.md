# On a hot path, keep the wrapper and cheapen the check

On a hot path, keep the [typed string](typed-strings.md) and make its check cheap: the cost is the check, not the
wrapper. For millions of values held in memory, store the raw form inside one type.

- **Keep the wrapper.** In a managed or compiled runtime, passing a small wrapper around costs close to nothing, so
  hot code is no reason to go back to raw strings.
- **Validate once, at the edge.** Don't re-validate something already typed. Where the language makes construction run
  the check twice (a parse function and a validating constructor), that is one more reason for the check to be cheap.
- **Choose the check by how often it runs.** A regex is fine for startup and config. Per request or in a loop, write
  the character loop: regex engines tend to allocate per call, a hand-written loop needn't.
- **Don't re-derive from the string.** A type that needs its parsed form holds it, or uses a cheap test. Parsing a URI
  inside `isLocal()` costs many times what checking the prefix does.
- **Save [`trusted`](trusted-path.md) for checks that stay expensive by hand**, such as parsing URIs or dates in bulk.
- **For millions of values held in memory, store the raw form.** Keep a raw array inside one type and return the
  wrapper from the accessor; millions of separate objects cost memory and, where there is a GC, tracing.

Measured numbers for each language live in its guide.
