# Tech spec: current password must not be checked against the new-password policy (#517)

Delivery scale: QUICK (bug fix, validation config plus contract snapshot, no new endpoint or field).

## Problem

`updateUser` (GraphQL) and `PATCH`/`PUT /api/users/{id}` (REST) validate the user's current password
(`UpdateUserMutationInput.password`, `UserPatchDto.oldPassword`, `UserPutDto.oldPassword`) with the
same rules as a new password (8-64 characters, a digit, an uppercase letter). A user whose stored
password predates or bypassed those rules (seeded, imported, social sign-in accounts, or after a
future tightening) gets a rule message instead of a password check and cannot update anything.

## Root cause

`config/validator/validation.yaml` applies the `Password` constraint (REST) or the equivalent
`Length`/`Regex` set (GraphQL) to the current-password field. The handler
(`UpdateUserCommandHandler::assertPasswordIsValid`) already verifies the hash correctly.

## Fix

- Current-password fields: `NotBlank` plus `Length(max: 255)` (same upper limit as `SignInDto`).
- `newPassword` rules are unchanged.
- OpenAPI snapshot (`.github/openapi-spec/spec.yaml`) and the two OpenAPI request factories:
  `oldPassword` has `maxLength: 255` and no password pattern. GraphQL schema is unchanged
  (`password: String!`).
- A wrong current password, compliant or not, still ends in `InvalidPasswordException`
  ("Old password is invalid").

## AC to test mapping

| Acceptance criterion                                                             | Test                                                                                               |
| -------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Current password rules reduced on all three DTOs; `newPassword` keeps full rules | `tests/Integration/User/Application/Processor/CurrentPasswordValidationIntegrationTest.php`        |
| Wrong current password (compliant or not) gives "Old password is invalid"        | Behat: `features/user_operations.feature` (PATCH, PUT), `features/user_graphql_operations.feature` |
| Non-compliant stored password can update `initials`                              | Behat PATCH and GraphQL scenarios "whose stored password breaks the password rules"                |
| Same user can set a compliant `newPassword`                                      | Behat PATCH, PUT and GraphQL scenarios                                                             |
| Non-compliant `newPassword` still rejected with the rule message                 | Behat PATCH, PUT and GraphQL scenarios; integration test                                           |
| OpenAPI contract matches                                                         | `UpdateUserRequestFactoryTest`, `ReplaceUserRequestFactoryTest`, spec snapshot                     |

## Impact

Files: `config/validator/validation.yaml`, two OpenAPI request factories and their tests, the OpenAPI
snapshot, two feature files, Behat GraphQL context and input, one integration test. No domain,
handler, schema or architecture change; `workspace.dsl` is untouched. #518 (profile changes without
the current password) is not blocked: it can make the field optional later without touching the
`newPassword` rules.

## Readiness self-check

- Problem, root cause and fix are stated and match the issue: PASS
- Every acceptance criterion maps to at least one test: PASS
- No API shape change (only the stricter-than-needed pattern on a request field is relaxed): PASS
- No quality config or threshold touched: PASS
