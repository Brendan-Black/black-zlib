# Don't build abstractions nobody uses

Interfaces are important; generality is not. **An abstraction nobody uses is useless by definition**, and every
reader still has to understand it. Two kinds of interface have the reader for a user and are fine: a [tagging
interface](../../definitions/tagging-interface.md), and one that tells the reader this is [one answer among
several](seams.md).

The usual offenders:

- An interface with one implementation, no test that substitutes it, and no story to tell, "in case we need to swap it
  later."
- A type parameter only ever instantiated with one type.
- A strategy, hook, or plugin point with exactly one strategy.
- A config flag or overload no caller passes a different value to.
- A base class extracted from one subclass.

The second implementation tells you what the abstraction should be. Build it then. Packages go the same way: [the
second project is the signal](../../philosophy/package-oriented.md).
