# Internal and external services

An *internal service* is one of your own: your other services, your own database. An *external service* is anything you
don't own: payment providers, third-party APIs.

Think of a meteor. If one takes out your datacenter, an internal service is one the same meteor probably takes down
too.

Where ownership and the meteor disagree (a managed database, a vendor's box in your rack, your own service in another
region), ask what the rule needs to know: can the test start the real thing? A database in a container is the real
thing, whoever hosts it in production.

See [internal services run for real, external get a pseudo](../conventions/testing/internal-external.md).
