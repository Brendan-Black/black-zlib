# Typed string

A string value that varies but has a shape (an email address, a currency code, a SKU, a version number), an identity
(a tenant ID, a customer ID: one must never be taken for another), or both. Also the wrapper type that enforces it:
`Sku` rather than a bare string. Free text (names, descriptions, search queries) has neither and isn't one.

An *opaque token* (a session token, an API key, a pagination cursor) has an identity and no shape. It gets a wrapper
because nothing may look inside it.

The same reasoning covers values that aren't strings: a numeric ID, an amount of money, a quantity with a unit.

See [wrap typed strings](../conventions/values/typed-strings.md).
