# Epics and stories (#518)

## Epic: profile changes with the right proof

### Story 1 rename without password

AC1 rename: initials only, no password, hash unchanged, no "password changed" e-mail.
Tests: `UpdateUserAuthorizationValidatorTest` (initials need no proof), `UpdateUserCommandHandlerTest`
(no hash, no `createPasswordChanged`, no revocation), `UpdateUserCommandHandlerIntegrationTest`,
Behat `profile_changes_without_password.feature` (GraphQL and REST rename, social-only rename).

### Story 2 e-mail change through a confirmed switch

AC2 recent sign-in accepted without password; stale rejected with "Re-authentication required."; 2FA required when on.
AC3 nothing changes before confirmation; confirmation makes the new address the confirmed one.
AC4 old address told on request and completion; cancel leaves the account unchanged.
Tests: `StepUpAuthenticationValidatorTest`, `UpdateUserAuthorizationValidatorTest`, `UserTest`/`UserEmailUpdateTest`,
`EmailChangeRequestedEventSubscriberTest`, `EmailChangedEventSubscriberTest`, `ConfirmEmailChangeCommandHandlerTest`,
`CancelEmailChangeCommandHandlerTest`, resolver tests, Behat (request, stale, 2FA missing/valid on GraphQL and REST,
confirm, cancel, token swap, unknown token).

### Story 3 password change unchanged

AC5 `newPassword` without the correct current password rejected; a social-only account cannot change a password
through `updateUser`. Tests: `UpdateUserAuthorizationValidatorTest`, Behat (GraphQL, REST, social-only).

### Story 4 hasPassword

AC6 social sign-in account reports `false`, `createUser` reports `true`. Tests: `OAuthUserResolverTest`, `UserTest`,
Behat (createUser true, social false).

### Story 5 first password

AC7 set once, then sign in; second call rejected. Tests: `SetPasswordCommandHandlerTest`,
`SetPasswordCommandHandlerIntegrationTest`, `SetPasswordMutationResolverTest`, Behat (set + sign in, twice, known
password, stale, 2FA missing/valid, weak password).

### Story 6 owner only and limits

AC8 non-owner/no token rejected: Behat (`setPasswordUser`). Limiters: `ApiRateLimitGraphQlResolverTest`.

### Story 7 contract

AC9 `.github/graphql-spec/spec`, `.github/openapi-spec/spec.yaml`, request factories and their tests.
