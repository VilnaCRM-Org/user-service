# Product brief (#518)

## Problem

Renaming always asks for the password; accounts created by social sign-in have a random password nobody knows
and cannot use `updateUser` at all; a client cannot tell whether an account has a usable password; and removing
the password check from an e-mail change would let anyone holding an open session move the account to their own
address and take it over.

## Outcome

- Renaming needs only the authenticated owner session.
- Changing the e-mail needs no password but a recent sign-in (and the second factor when enabled), and the switch
  only happens after the new address confirms it; the old address is told and can cancel.
- `hasPassword` tells the owner (and the CRM settings page) whether a password exists that the owner knows.
- A social-only account can set its first password once with `setPasswordUser`.
- Changing an existing password still needs the current password.

## Users

Users who signed up with Google, GitHub, Facebook or Twitter; every user who edits a name or an e-mail; the CRM
settings page (VilnaCRM-Org/crm#330).

## Out of scope

Social unlink (#520, will read `hasPassword`), REST endpoints for the new operations, backfilling `hasPassword`
for social accounts created before this change.
