# PRD: stable `extensions.code` on GraphQL errors (issue #522)

Delivery scale: FULL (cross-cutting GraphQL error contract, consumed by the CRM frontend).

## Problem

A GraphQL client cannot tell domain or not-found errors apart: the custom normalizers return only a
translated `message`, dropping `extensions`, `path` and `locations`. Clients match translated text,
which breaks with every language and wording change. The REST HTTP status (`exceptionToStatus`)
never reaches GraphQL.

## Functional requirements

- FR-1: every `DomainException` subclass declares a stable code; the code list is in the
  issue's table.
- FR-2: `DomainExceptionNormalizer` keeps `path`/`locations`, keeps the translated `message`, and
  adds `extensions.code`, `extensions.status` (same mapping as `exceptionToStatus`) and exception
  data (`retryAt` for `UserTimedOutException`).
- FR-3: `NotFoundExceptionNormalizer` does the same: `USER_NOT_FOUND` for user IRIs, `NOT_FOUND`
  otherwise, status 404.
- FR-4: validation errors get `extensions.code = VALIDATION_FAILED` and keep `violations`; the
  `UniqueEmail` violation carries `code = EMAIL_ALREADY_REGISTERED`.
- FR-5: HTTP exceptions (two-factor flows and any future one) get a code by a general mapping:
  known message first (issue comment codes), otherwise derived from the status.
- FR-6: the codes are documented in `docs/graphql-error-codes.md` as API contract; a released
  code never changes.
- FR-7: tests assert `extensions.code` in `en` and `uk`.

## Non-functional requirements

- NFR-1 backward compatibility: `message` text and language behaviour are unchanged; only fields
  are added.
- NFR-2 completeness: a unit test fails if a `DomainException` has no code, a duplicate code, a
  changed released code, no status mapping or no documentation entry.
- NFR-3 no new REST behaviour; no schema change (errors are not part of the SDL).
- NFR-4 hexagonal rules: Domain stays framework-free (codes are plain strings on the exception).

## Out of scope

- REST error bodies; OAuth (non-`DomainException`) errors; renaming messages; a per-violation code
  for constraints other than `UniqueEmail`.

## Acceptance criteria

Taken from the issue: wrong current password, unknown id (`updateUser`, `deleteUser`,
`resendEmailToUser`), resend too soon with ISO 8601 `retryAt`, unknown confirmation token, taken
e-mail both ways, shape kept (`message` and `path`), completeness enforced by a unit test, docs
published.
