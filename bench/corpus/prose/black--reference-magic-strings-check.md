# The repeated-literal check

**Reference, not a rule.** This is what each language's tooling implements for [magic
strings](../conventions/values/magic-strings.md). What "project", "constant" and "module" mean in a given language,
and the settings, are in that language's `guide/conventions/values/magic-strings.md` and README.

The check reports a *repeated literal*: the same string value in two or more literals of one project's non-test code.
It lists every place the value appears.

## Matching

- **Identical, or not a match.** Same characters, same case, nothing trimmed or normalised. `"orderId"` matches
  `"orderId"` and nothing else: not `"orderid"`, and not `"orderIdList"`, which contains it.
- **Values, not spellings.** Escapes are resolved first, so an escaped character matches the plain one, and a raw or
  multi-line string matches a plain literal with the same value.

## What is reported

**A string value written twice is an error**, wherever the two literals sit.

Each literal is one of three kinds, which matter only to the exceptions below and to the settings:

| Kind | What it is |
|---|---|
| Argument | Passed straight to a function, method or macro: `get("status")`, `listOf("a")`. Also the literal receiving a method call, as in `"SHIPPED".equals(s)` |
| Definition | The value of a named constant, or an argument of an enum constant |
| Elsewhere | Anything else: assignments, returns, comparisons, `case` and match arms, and a literal a value is built from (an optional's `some("hard")`, a variant, a record) |

- **Constants alone aren't reported.** A value whose literals are all definitions is two names for two concepts that
  share a spelling (`"metadata"` as a command and as a table name).
- **A literal beside a constant it could use is reported**, passed as an argument or not, and the report lists the
  constant among the places.
  - *Which constants count.* One whose whole value is the string (an entry in a table is no name for it), and which
    the literal could name: it is public, or the literal is in its module, or in its own file for a private one.
    Another module's private constant, or an executable's constant seen from its library, plays no part: the literal
    is judged as if that constant weren't there.
  - *The fix depends on the concept.* If the constant names the same concept, use it. If it names another concept
    that shares the spelling (`attributes::DIFF`, the attribute, beside `"diff"` as a command name), give the literal
    a name of its own: using the other concept's constant is the merge [two concepts, one
    spelling](../conventions/values/magic-strings.md#two-concepts-one-spelling) warns against.

Errors are always listed. Where a project has lowered a level to a warning, warnings are counted on one line, with
every place on request, so the build's output stays readable.

## Not counted at all

- **Messages.** Prose, by position: the format string of formatting, printing, logging and panicking calls; the
  message of an error, an exception, or an assertion; the field labels of hand-written debug output
  ([debug strings](../conventions/values/debug-strings.md)). The tool can't read prose for embedded values, so name
  those yourself.
- **Labels.** A literal passed straight to a parameter of the project's own code that only ever goes into a message:
  `check("JSON", token)`, where `check` puts its first argument in an error and nowhere else.
  - A parameter that is also compared, stored or returned is a value, not a label. So is one that goes through another
    call first (`log(toJson(item))`: a log line can carry data), and any parameter of code outside the project.
  - Only a call that can reach the project's own code counts: unqualified, on `self` or `this`, or through the
    project's own type or module. A call into the standard library, such as reading a file or adding to a list, is
    not the project's, whatever the project calls its own functions.
- **No letter.** Punctuation (`", "`, `"\n"`, `"/"`) means nothing on its own, and two numbers (`"1"`, `"404"`) are
  more often coincidence than one value. A backslash and the letter after it (`"\\t"`, an escape spelled out, as in a
  regular expression) don't count as a letter.
- **Whitespace.** A value with a space, tab or newline. Keys, headers, flags and statuses have none, so it is almost
  always text for people. A project can opt in.
- **Generated code.** Files under the build directory, and files the language's convention marks as generated.
- **Annotations and attributes**, which configure tools, and **test code**.

## Settings

A project can loosen the check, for itself or any part of itself, down to a single module. A value that spans parts
takes the most severe level and the narrowest proximity among them.

- **The argument level and the elsewhere level.** Each is an error by default and can be lowered to a warning or
  turned off. A value has the argument level if any of its literals is an argument, and the elsewhere level if none
  is.
- **Whitespace.** Whether values with whitespace count. They don't by default.
- **Proximity.** How close together a value's literals may sit and go unreported. The default is none: a repeat is
  reported wherever it sits. A project can set it to a statement, a function, a file, a module, or the whole project,
  which reports nothing. A constant among the literals is always reported, whatever the proximity.
  - As a proximity, a *statement* includes a branch's head (a match arm's pattern and guard, a `case`'s labels, an
    `if`'s condition) with the first statement it leads to, and no more: `case "--author" => value("--author")`.
  - It is measured by the code, not its lines, so where the formatter breaks them doesn't matter.

## The limit

No check that matches strings can tell apart two concepts that share a spelling. `"-n"` is `--no-checkout` to one
command and a count to another, and nothing in the syntax says so. Scoping the check to a file would hide those, and
also the case that matters most: a producer in one file and its consumer in another. A project with a lot of such
noise can widen its proximity or lower a level.
When a reported value really is two concepts, [name
each](../conventions/values/magic-strings.md#two-concepts-one-spelling).
