# Log what someone will need to find out

A log line is for a person who wasn't there. Write one when someone will need to know that this happened, and say
enough for them to act on it without the source open. A log nobody reads teaches people to stop reading the log.

- **An error is something a person must look at.** If nobody needs to act, it isn't an error, and a [designed
  fallback](../../correctness/errors/dont-swallow.md) may need no line at all.
- **A warning is what becomes an error if left.** A call that succeeded on its third attempt, a queue near its limit.
- **Info is what the system did**, at the grain of a request or a job, not of a function call.
- **Say which one.** The order, the tenant, the request: your own IDs, and no [personal
  data](../../correctness/values/secrets-in-logs.md).
