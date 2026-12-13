# Pass dependencies in; don't reach for them

Code receives its collaborators from whoever creates or calls it, as constructor arguments or function parameters. It
never fetches them from a global, a static, a service locator, or the environment. The one place that
does is the entry point, which builds everything and hands it down.

```
OrderShipper(warehouse: Warehouse, clock: Clock)     // built with its collaborators
ship(order, warehouse: Warehouse, clock: Clock)      // or handed them per call
```

- **Dependencies are visible.** The signature lists everything the code needs. Nine collaborators means it is doing
  too much, and fetching them from somewhere hides that.
- **Tests need no framework.** `OrderShipper(pseudoWarehouse, fixedClock)`.
- **Nothing is half-built.** A value can't exist without its dependencies, and they don't change afterwards
  ([restrictive defaults](restrictive-defaults.md)).
- **One place builds everything.** The entry point (`main`, or the framework's wiring) reads the configuration and the
  environment, constructs the objects, and passes them in.
- **An optional dependency is still passed in**, as the optional type or a do-nothing implementation, so its absence
  shows in the signature. Those are rare: most are a default value in disguise.

How to pass them in (constructor, generic parameter, trait object, plain function argument) is in the language's
guide.
