# Black: rule index

My style guide, one rule per file, for any language. Read this index; open a rule's file only when the rule is in play
for the code at hand. Each file's title is its row here, and its first paragraph states the rule and where it stops,
which is often enough.

- **The columns.** *When* is what you are doing when the rule comes into play; *Unless* is where it usually stops. A
  blank *Unless* means no usual stopping place, not that [judgement](philosophy/judgement.md) is suspended.
- **The Kind column.** Most rules are conventions, which yield to the code you are in. A rule marked `correctness`
  doesn't. The file's folder (`correctness/` or `conventions/`) says the same.
- **Language specifics** live in each language's repo, at the same path under `guide/`:
  `black-java/guide/conventions/values/typed-strings.md` adds Java to `conventions/values/typed-strings.md`. No such
  file means the rule applies as written. Each language's `guide/INDEX.md` lists its files and the enforcing tools.
- **Terms** used in a particular sense are defined under [Definitions](#definitions), and linked from the rules.
- **Layout** (indentation, braces, line length, import order) is left to the formatter, and the build enforces it.

## Philosophy

| Rule | When | Unless | File |
|---|---|---|---|
| Use your judgement; when you don't know, throw | A rule doesn't fit, two rules pull apart, or you can't tell | | [philosophy/judgement](philosophy/judgement.md) |
| Follow the code you are in | Working in existing code | The local way breaks a correctness rule | [philosophy/consistency](philosophy/consistency.md) |
| Package-Oriented Programming | You are about to write, or copy, something you have already written | It is one project's business alone; a copy buys performance you need | [philosophy/package-oriented](philosophy/package-oriented.md) |

## Design

| Rule | Kind | When | Unless | File |
|---|---|---|---|---|
| Interfaces at seams, not everywhere | | Adding an interface, a trait, or a base class | | [conventions/design/seams](conventions/design/seams.md) |
| Don't build abstractions nobody uses | | Adding a type parameter, a hook, a flag, or an interface with one implementor | Its user is the reader: a tagging interface, or one answer among several | [conventions/design/no-unused-abstractions](conventions/design/no-unused-abstractions.md) |
| Declare the least interface, keep the identity | | Declaring a variable, a parameter, or a dependency | You need a concrete type's guarantee | [conventions/design/least-interface](conventions/design/least-interface.md) |
| Don't chain interfaces that aren't definitional | | One interface extends another | The child can't stand alone | [conventions/design/no-chained-interfaces](conventions/design/no-chained-interfaces.md) |
| Closed, immutable, least-visible by default | | Declaring a type, a field, or a member | Something needs it looser | [conventions/design/restrictive-defaults](conventions/design/restrictive-defaults.md) |
| Pass dependencies in; don't reach for them | | Code needs a collaborator | You are the entry point, which builds everything | [conventions/design/constructor-injection](conventions/design/constructor-injection.md) |
| Names say what; comments say why | | Naming something; writing a comment | | [conventions/design/names-and-comments](conventions/design/names-and-comments.md) |

## Values

Framed by:

| Rule | When | Unless | File |
|---|---|---|---|
| Make the type say it | You know something about a value that its type doesn't say | The value doesn't earn a type | [philosophy/make-the-type-say-it](philosophy/make-the-type-say-it.md) |

| Rule | Kind | When | Unless | File |
|---|---|---|---|---|
| No HTML, SQL, or shell from string forms or concatenation | correctness | Producing HTML, SQL, or a shell command | A fixed HTML template with every slot escaped | [correctness/values/no-markup-from-strings](correctness/values/no-markup-from-strings.md) |
| No secrets or personal data in logs | correctness | Logging; writing an error message or a string form | | [correctness/values/secrets-in-logs](correctness/values/secrets-in-logs.md) |
| Measure elapsed time with a monotonic clock | correctness | Measuring an age, a duration, or a timeout | The age must survive a restart or cross machines | [correctness/values/monotonic-time](correctness/values/monotonic-time.md) |
| Nulls don't cross boundaries you own | | Writing a non-private signature; receiving a value that may be null | An announced nullable field; private helpers | [conventions/values/nulls](conventions/values/nulls.md) |
| Name magic strings | | Writing a string literal the code depends on | Used once; handled in one place | [conventions/values/magic-strings](conventions/values/magic-strings.md) |
| Wrap typed strings | | A string with a shape or an identity is passed around | It never leaves a function; you built it from a template | [conventions/values/typed-strings](conventions/values/typed-strings.md) |
| On a hot path, keep the wrapper and cheapen the check | | A typed string is on a hot path | Millions held in memory: store the raw form | [conventions/values/typed-strings-cost](conventions/values/typed-strings-cost.md) |
| Validate by default; skip only through a named `trusted` | | Profiling says a validation check costs too much | | [conventions/values/trusted-path](conventions/values/trusted-path.md) |
| A type's string form is debug output | | Writing or calling a type's string form | Small, context-free value wrappers | [conventions/values/debug-strings](conventions/values/debug-strings.md) |

## Errors

Framed by:

| Rule | When | Unless | File |
|---|---|---|---|
| Error-Oriented Programming | Designing anything that can fail | | [philosophy/failure-first](philosophy/failure-first.md) |

| Rule | Kind | When | Unless | File |
|---|---|---|---|---|
| Don't swallow errors | correctness | Writing a catch block | You can retry, fall back, or translate | [correctness/errors/dont-swallow](correctness/errors/dont-swallow.md) |
| Leave nothing half-done | correctness | An operation changes more than one thing | It crosses services: make it safe to retry | [correctness/errors/nothing-half-done](correctness/errors/nothing-half-done.md) |
| Fail early, fail loudly | | Data enters; a value is constructed | | [conventions/errors/fail-early](conventions/errors/fail-early.md) |
| Expected outcomes go in the return type | | A caller must handle an outcome | Callers don't branch on it | [conventions/errors/expected-failures](conventions/errors/expected-failures.md) |
| Write error messages for the person debugging | | Writing an error message | | [conventions/errors/messages-for-debuggers](conventions/errors/messages-for-debuggers.md) |
| Errors the reader can't trace get a code | | An error reaches someone without the source | The reader has the source: a unique message is enough | [conventions/errors/messages-for-callers](conventions/errors/messages-for-callers.md) |
| Test the failure path | | Testing code that calls something that can fail | | [conventions/errors/test-the-failure-path](conventions/errors/test-the-failure-path.md) |
| Log an error once, where it stops | | Writing a request handler, a job runner, or a thread's entry point | | [conventions/errors/where-errors-stop](conventions/errors/where-errors-stop.md) |
| Retry only what is safe to repeat | | Calling something that may fail for a moment | | [conventions/errors/retries](conventions/errors/retries.md) |
| Log what someone will need to find out | | Writing a log line | | [conventions/errors/logging](conventions/errors/logging.md) |

## Testing

Framed by:

| Rule | When | Unless | File |
|---|---|---|---|
| Tests are hermetic, and worth having | Writing, changing, or deleting a test | An inherited test you can't yet improve; a labelled smoke test outside the merge gate | [philosophy/hermetic-tests](philosophy/hermetic-tests.md) |
| Every bug becomes one more test case | A bug is reported; building test fixtures | | [philosophy/every-bug-a-test](philosophy/every-bug-a-test.md) |
| If you can't test it, fix it | A test seems to need something already live | | [philosophy/untestable-means-fix](philosophy/untestable-means-fix.md) |

| Rule | Kind | When | Unless | File |
|---|---|---|---|---|
| Tests are self-contained | | Writing a test | The code you are in makes one impractical; a labelled smoke test outside the merge gate | [conventions/testing/self-contained](conventions/testing/self-contained.md) |
| A test can fail for a reason you care about | | Writing a test; reviewing one you inherited | It is a regression case from a real bug | [conventions/testing/substantive](conventions/testing/substantive.md) |
| Test what you promise, not how you did it | | Writing an assertion | Callers rely on it: an error code, a wire format | [conventions/testing/promises](conventions/testing/promises.md) |
| Test each behaviour once, at the cheapest level that shows it | | Choosing where a test goes; adding a case | The behaviour only appears when the parts are put together | [conventions/testing/once](conventions/testing/once.md) |
| The merge gate stays fast | | Adding a slow test; the suite has started to drag | The test catches what nothing cheaper can | [conventions/testing/fast-gate](conventions/testing/fast-gate.md) |
| Internal services run for real, external get a pseudo | | A test needs a service | An internal one isn't practical to run | [conventions/testing/internal-external](conventions/testing/internal-external.md) |
| Pseudos are strict and inspectable | | Writing a stand-in for a test | | [conventions/testing/pseudos](conventions/testing/pseudos.md) |

## Reference

The build's check for magic strings, specified for the language repos that implement it:
[reference/magic-strings-check](reference/magic-strings-check.md). Not a rule; read it only to change or dispute the
check.

## Definitions

| Term | Means | File |
|---|---|---|
| Interface | A type callers program against in place of the one doing the work: interface, abstract or parent class, trait, wire contract | [definitions/interface](definitions/interface.md) |
| Tagging interface | An empty interface that says what a type is; its user is the reader | [definitions/tagging-interface](definitions/tagging-interface.md) |
| Chained interface | One bound into an inheritance tree it doesn't need to make sense alone | [definitions/chained-interface](definitions/chained-interface.md) |
| Seam | Where one implementation must swap for another, or you promise code you don't control | [definitions/seam](definitions/seam.md) |
| Boundary, edge | Boundary: anything non-private. Edge: where values enter from something you don't control | [definitions/boundary](definitions/boundary.md) |
| Magic string | A literal that carries meaning the code depends on | [definitions/magic-string](definitions/magic-string.md) |
| Typed string | A string that varies but has a shape, an identity, or both; or the wrapper type that enforces it | [definitions/typed-string](definitions/typed-string.md) |
| Pseudo | A hand-written stand-in, behind the same interface, for what a test can't run for real | [definitions/pseudo](definitions/pseudo.md) |
| Hermetic | Self-contained (its result depends on your code and nothing else) and substantive (it can fail for a reason someone cares about) | [definitions/hermetic](definitions/hermetic.md) |
| Internal and external services | Yours, which the meteor that hits you also takes out; or anything you don't own. In doubt: can the test start the real thing? | [definitions/internal-service](definitions/internal-service.md) |
