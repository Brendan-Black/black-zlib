# Don't chain interfaces that aren't definitional

Don't bind an interface into an inheritance tree it doesn't need (a [chained
interface](../../definitions/chained-interface.md)): it bakes one layer's concern into another layer's types. Chain
only when the child can't stand alone.

`interface User extends CacheableObject` (with `getCacheKey()` narrowed to `UserId`) isn't wrong today; it paints you
into a corner. A user is not *definitionally* cacheable. Caching is the cache layer's concern, and with it baked into
`User`, a user can't go anywhere without the cache coming along. The day someone wants users shared across services
without the cache, you split `User` into a `UserConcept` and a leftover `User extends CacheableObject, UserConcept`,
and every further concern multiplies the combinations. Better not to play:

```
type User { username }               // a plain value type
userCache: Cache<UserId, User>       // the cache knows about users; users know nothing of the cache
```

This isn't [speculative generality](no-unused-abstractions.md): declining to chain builds nothing. Where an existing
chain can't be unpicked, keep the two apart and join them in a third, empty interface for the code that needs both:
`interface CacheableUser extends User, CacheableObject {}`.

Chain where the extending interface makes no sense alone: `Eukaryote extends Cell` (a eukaryote with no cell is no
eukaryote). When the relationship is definitional, chain. When it **is not**, take a second look.
