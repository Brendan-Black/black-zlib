# Log an error once, where it stops

An error nobody handles travels until something has to stop it: a request handler, a job runner, the main loop, the
top of a thread. Log it there, once, with its cause, and tell whoever was waiting that it failed.

- **Once.** Code that logs an error and rethrows it puts the same failure in the log three times, at three depths. Add
  context as it passes ([don't swallow](../../correctness/errors/dont-swallow.md)); log where it stops.
- **With its cause.** The whole chain and the stack: the [debugging-grade message](messages-for-debuggers.md).
- **Tell whoever was waiting.** A failed request gets a failure response, with a [code](messages-for-callers.md) where
  its reader can't trace it, and none of the internals. A background job records that it failed, somewhere a person
  will look.

A thread or task whose error nobody collects is a swallow with extra steps.
