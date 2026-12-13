# A test can fail for a reason you care about

Before keeping a test, name the bug that would turn it red. If you can't, it tests nothing, and it isn't
[hermetic](../../definitions/hermetic.md) however self-contained it is. A test that can't fail, or only repeats another,
gets deleted: it is cost with no return, and removing it is an improvement. In inherited code, whether you are sure
enough of a test's purpose to delete it is [judgement](../../philosophy/judgement.md).

The usual tests that check nothing:

- **Asserting a stand-in returned what the test told it to.** Script a lookup to return `42`, call through, assert
  `42`. It passes whatever the code in between does. A [pseudo](pseudos.md) earns its keep when the assertion is on
  what your code did with the answer.
- **A getter, or a constructor that assigns a field.** There is no logic to be wrong. A constructor that validates is
  different: test what it rejects.
- **What the type already proves.** A `Sku` can't be invalid once it exists ([make the type
  say it](../../philosophy/make-the-type-say-it.md)), so a test that callers reject a bad `Sku` re-proves the
  compiler. Test the `Sku` constructor once, and stop there.
- **A third-party library's behaviour.** That the JSON parser parses JSON is its authors' test. Test what your code
  does with the result, and the [failure path](../errors/test-the-failure-path.md) when it can't.

Coverage says which lines ran, not what was checked. A test with no assertions raises it as well as a good one, so it
is a map of what nothing touches, not a target.

A regression case from a reported bug stays, however simple it looks: it fails for the reason somebody once cared
about ([every bug becomes one more test case](../../philosophy/every-bug-a-test.md)).
