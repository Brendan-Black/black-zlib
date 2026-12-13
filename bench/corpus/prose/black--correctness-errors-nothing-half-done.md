# Leave nothing half-done

A failure partway through an operation should leave the system as it was, not somewhere in between. Where that can't
be had, as across services, leave it in a state a retry completes.

Use transactions where you have them. Where you don't, build the complete result first and commit it in one step
(write a temporary file, then rename it over the original). Operations that cross service boundaries can't be undone
as one, so make them safe to retry.
