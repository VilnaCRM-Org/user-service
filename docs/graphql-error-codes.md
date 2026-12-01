# GraphQL Error Codes

Every GraphQL error raised by a domain rule, a missing item, a failed validation or an HTTP-level
failure carries a stable, machine-readable `extensions.code`. Clients must branch on the code,
never on the `message`: the message is translated into the request language (`Accept-Language`)
and its wording may change.

**The codes are part of the API contract. Once a code is released it never changes.** A new
situation gets a new code; an old code is never renamed or reused.

## Error shape

```json
{
  "errors": [
    {
      "message": "Old password is invalid",
      "path": ["updateUser"],
      "locations": [{ "line": 2, "column": 3 }],
      "extensions": { "code": "INVALID_PASSWORD", "status": 400 }
    }
  ],
  "data": { "updateUser": null }
}
```

| Field                   | Meaning                                                                         |
| ----------------------- | ------------------------------------------------------------------------------- |
| `message`               | Human-readable text, translated as before (unchanged by this contract).         |
| `path`, `locations`     | Standard GraphQL error position.                                                |
| `extensions.code`       | Stable code from the tables below.                                              |
| `extensions.status`     | The HTTP status REST reports for the same failure (`exceptionToStatus`).        |
| `extensions.<data>`     | Exception data, such as `retryAt`, documented next to the code that carries it. |
| `extensions.violations` | Validation errors only: `[{ path, message, code? }]`.                           |

## Domain errors

| Code                                | Status | Raised when                                                     | Extra extensions             |
| ----------------------------------- | ------ | --------------------------------------------------------------- | ---------------------------- |
| `INVALID_PASSWORD`                  | 400    | The current password is wrong                                   |                              |
| `EMAIL_ALREADY_REGISTERED`          | 409    | The e-mail is taken (`DuplicateEmailException`)                 |                              |
| `USER_NOT_FOUND`                    | 404    | `UserNotFoundException`                                         |                              |
| `CONFIRMATION_TOKEN_NOT_FOUND`      | 404    | The confirmation token is unknown                               |                              |
| `CONFIRMATION_RESEND_TOO_SOON`      | 429    | A confirmation e-mail was sent too recently                     | `retryAt` (ISO 8601, `ATOM`) |
| `PASSWORD_RESET_TOKEN_NOT_FOUND`    | 404    | The password reset token is unknown                             |                              |
| `PASSWORD_RESET_TOKEN_EXPIRED`      | 400    | The password reset token has expired                            |                              |
| `PASSWORD_RESET_TOKEN_ALREADY_USED` | 400    | The password reset token was already used                       |                              |
| `PASSWORD_RESET_TOKEN_MISMATCH`     | 400    | The password reset token belongs to another user                |                              |
| `PASSWORD_RESET_RATE_LIMITED`       | 429    | Too many password reset requests                                |                              |
| `EMAIL_CHANGE_TOKEN_NOT_FOUND`      | 404    | The e-mail change token is unknown                              |                              |
| `EMAIL_CHANGE_TOKEN_EXPIRED`        | 400    | The e-mail change token has expired                             |                              |
| `PASSWORD_ALREADY_SET`              | 409    | The account already has a known password                        |                              |
| `INVALID_AVATAR`                    | 422    | The uploaded profile photo is rejected                          |                              |
| `LAST_SIGN_IN_METHOD`               | 409    | `unlinkSocialIdentityUser` would remove the last sign-in method |                              |
| `SOCIAL_IDENTITY_NOT_FOUND`         | 404    | `unlinkSocialIdentityUser` for a provider that is not linked    |                              |

The other social sign-in refusals (`PROVIDER_ALREADY_LINKED`, `PROVIDER_ACCOUNT_ALREADY_LINKED`,
`SOCIAL_IDENTITY_UNLINKED`, `LINK_SESSION_ENDED`) never reach GraphQL: they surface only on the REST
and redirect flows, where the public value stays lowercase (for example `social_identity_unlinked`).
`OAuthExceptionListener` maps each of them explicitly for REST and the link callback uses the lowercase
code for the redirect; a unit test pins that both equal `strtolower()` of the code.

Each domain exception declares its code in `getErrorCode()`. A unit test fails if a
`DomainException` has no code, if two codes collide, if a released code changes, if its status is
missing from `domain_exception_to_status` (`config/services.yaml`, kept equal to `exceptionToStatus`
in `config/api_platform/resources/`), or if the code is missing from this page.

## Not-found errors

| Code             | Status | Raised when                                 |
| ---------------- | ------ | ------------------------------------------- |
| `USER_NOT_FOUND` | 404    | `Item "/api/users/…" not found.` (user IRI) |
| `NOT_FOUND`      | 404    | Any other `Item "…" not found.`             |

## Validation errors

| Code                | Status | Raised when                          |
| ------------------- | ------ | ------------------------------------ |
| `VALIDATION_FAILED` | 422    | One or more input constraints failed |

`extensions.violations` keeps `path` and `message`. A violation that has a stable code of its own
also carries `code`:

| Violation code             | Raised when                                    |
| -------------------------- | ---------------------------------------------- |
| `EMAIL_ALREADY_REGISTERED` | The e-mail failed the `UniqueEmail` constraint |

A taken e-mail reaches a client in one of two ways, and both use the same code: as a violation of a
`VALIDATION_FAILED` error, or, when the database rejects the duplicate, as a
`DuplicateEmailException` whose own `extensions.code` is `EMAIL_ALREADY_REGISTERED`.

## HTTP-level errors (two-factor and others)

Errors raised as HTTP exceptions keep their `message` and `extensions.status`, and get a code.
A known message gets its own code; any other HTTP exception gets a code derived from its status,
so a new exception never reaches a client without one.

| Code                             | Status | Operation(s)                                          | Message                                       |
| -------------------------------- | ------ | ----------------------------------------------------- | --------------------------------------------- |
| `TWO_FACTOR_CODE_INVALID`        | 401    | `completeTwoFactorUser`, `confirmTwoFactorUser`       | Invalid two-factor code.                      |
| `TWO_FACTOR_SESSION_EXPIRED`     | 401    | `completeTwoFactorUser`                               | Invalid or expired two-factor session.        |
| `TWO_FACTOR_SETUP_NOT_INITIATED` | 401    | `confirmTwoFactorUser`                                | Two-factor setup not initiated.               |
| `TWO_FACTOR_NOT_ENABLED`         | 403    | `disableTwoFactorUser`, `regenerateRecoveryCodesUser` | Two-factor authentication is not enabled.     |
| `REAUTHENTICATION_REQUIRED`      | 403    | `regenerateRecoveryCodesUser`                         | Re-authentication required.                   |
| `TWO_FACTOR_ALREADY_ENABLED`     | 409    | `setupTwoFactorUser`, `confirmTwoFactorUser`          | Two-factor authentication is already enabled. |

The authenticated-user resolver also throws `Authentication required.` (401) when the user behind
the token is missing or ambiguous. It has no dedicated code on purpose and falls back to
`UNAUTHORIZED`.

Fallback codes, by status of the HTTP exception:

| Status    | Code                   |
| --------- | ---------------------- |
| 400       | `BAD_REQUEST`          |
| 401       | `UNAUTHORIZED`         |
| 403       | `FORBIDDEN`            |
| 404       | `NOT_FOUND`            |
| 409       | `CONFLICT`             |
| 422       | `UNPROCESSABLE_ENTITY` |
| 429       | `TOO_MANY_REQUESTS`    |
| other 4xx | `CLIENT_ERROR`         |
| 5xx       | `SERVER_ERROR`         |

The message-to-code table lives in `HttpExceptionErrorCodeResolver`. The message is the matching
key, so each one lives in a single public `TWO_FACTOR_*_MESSAGE` constant on `User`; every throw
site and the resolver's private map reference that constant instead of repeating the text. A unit test fails if a mapped constant is no longer
used at a throw site in `src`, so a reword cannot silently drop its code. To change a message,
edit the constant on `User`.

## Adding a code

1. Add the constant and `getErrorCode()` to the new `DomainException` subclass (or extend the
   resolver for an HTTP exception).
2. Add its status to `exceptionToStatus` in both resource files and to `domain_exception_to_status`.
3. Add it to this page and to a Behat scenario in `features/graphql_error_codes.feature`
   (the social unlink codes `LAST_SIGN_IN_METHOD` and `SOCIAL_IDENTITY_NOT_FOUND` are asserted in
   `features/social_identity_linking.feature`).
4. For a new `DomainException` subclass only, add its code to
   `DomainExceptionCatalogueTest::RELEASED_CODES` (HTTP codes do not go there). Never change an
   existing entry: that test fails when a released code changes.

## Implementation

- `DomainExceptionNormalizer` and `NotFoundExceptionNormalizer` build the
  error from `Error::jsonSerialize()`, which keeps `path` and `locations`.
- `HttpExceptionCodeNormalizer` and `ValidationExceptionCodeNormalizer` decorate API Platform's
  GraphQL normalizers and only add the code.
