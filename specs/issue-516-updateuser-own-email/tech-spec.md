# Tech spec: GraphQL updateUser accepts the caller's own e-mail (#516)

Delivery scale: QUICK (bug fix, no API contract change, 6 source/test areas).

## Problem

`updateUser` over GraphQL rejects the caller's own unchanged e-mail (and a
case variant of it) with `email: This email address is already registered`.

## Root cause

`EmailUniquenessValidator` excuses the matching record only when the `id`
route attribute equals that record's id. `POST /api/graphql` has no `{id}`
placeholder, so the caller's own record counts as a conflict.

## Fix

- `UpdateUserMutationInput` gains an optional `userId`.
- `UserUpdateMutationResolver` passes the already loaded `$item->getId()` to
  `UpdateUserMutationInputTransformer::transform($args, $userId)`.
- `UniqueEmailConstraintValidator` reads `userId` from the validated object
  (`context->getObject()`) and hands it to
  `EmailUniquenessValidator::isUnique($email, $currentUserId)`.
- An explicit id wins; otherwise the route id is used, so REST is unchanged.

Letter-case decision (user decision, option A): a case-only resubmission of
the stored e-mail (`own@` as `Own@`) is treated as unchanged.
`User::processNewEmail` compares the normalized (trimmed, lower-cased)
addresses, so nothing changes: the stored e-mail keeps its original case, the
account stays confirmed and no `EmailChanged` event (confirmation e-mail) is
emitted. This applies to REST PATCH/PUT and GraphQL alike. A real change
still unconfirms the account and emits the event.

The updated user's id travels through `CurrentUserIdAwareInterface`
(`User/Domain/Contract`), implemented by `UpdateUserMutationInput`.

## AC to test mapping

| AC                                                                         | Test                                                                                                                                                                                                                                                               |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Own exact e-mail accepted over GraphQL                                     | Behat "Updating user keeping own unchanged email"                                                                                                                                                                                                                  |
| Own case-variant e-mail accepted, original e-mail and confirmed state kept | Behat GraphQL "resubmitting own email with different letter case", Behat REST "Replacing user resubmitting own email with different letter case", `UserEmailUpdateTest::testCaseOnlyEmailResubmissionIsTreatedAsUnchanged`, `testRealEmailChangeUnconfirmsTheUser` |
| Rest of the update applied (initials)                                      | both GraphQL own-email scenarios assert `initials`                                                                                                                                                                                                                 |
| Other user's e-mail still rejected                                         | existing Behat "Updating user to duplicate email"; unit `testRejectsAnotherUsersEmailFromMutationInput`                                                                                                                                                            |
| Id carried without route                                                   | `EmailUniquenessValidatorTest::testExplicitCurrentUserId*`, `UniqueEmailConstraintValidatorTest::testAllowsOwnEmailFromMutationInputWithoutRoute`, transformer/input/resolver tests                                                                                |
| REST unchanged                                                             | existing route-based unit tests untouched                                                                                                                                                                                                                          |

## Impact

Application layer only (Shared validator, User resolver/transformer/input).
No schema, OpenAPI or GraphQL snapshot, workspace.dsl or env change.

## Readiness self-check

- Acceptance criteria testable: yes. Deptrac clean, PHPMD clean.
- No new directories or class types.
