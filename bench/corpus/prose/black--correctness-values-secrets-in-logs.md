# No secrets or personal data in logs

Passwords, tokens, keys, and personal data never reach a log, an error message, or debug output, directly or through a
generated string form.

Personal data is what identifies a person to an outsider: a name, an email address, a postal address, a phone number,
a card number. Your own opaque IDs (customer 4471) are how you find the record, and belong in the message.

- **Mind generated string forms.** A derived or generated one includes every field, secrets too. Override it for those
  types, or keep secrets in a wrapper whose string form is redacted (`EmailAddress[redacted]`).
- **Don't echo rejected input that may be personal.** "not an email address" is enough.
