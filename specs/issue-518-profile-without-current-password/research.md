# Research: profile changes without the current password (#518)

## Current behaviour (main plus #516 and #517)

- `updateUser` (GraphQL) and `PATCH`/`PUT /api/users/{id}` (REST) go through `UpdateUserCommandHandler`.
  The handler verified the current password on every call and always re-hashed `newPassword ?? password`.
- `UserUpdate` carried a non-null `newPassword` and `oldPassword`; the resolvers filled `newPassword` with the
  current password when no new one was sent, so a hash was rewritten and a "password changed" check was
  decided by `newPassword === oldPassword`.
- `User::update()` replaced the e-mail at once and set `confirmed = false`; `EmailChangedEventSubscriber` sent
  a confirmation token for the new address only. The old address was never told.
- `OAuthUserFactory` stores `bin2hex(random_bytes(32))` as the password. Nothing marks the account.
- Existing re-authentication feature: `RegenerateRecoveryCodesCommandHandler` accepts a session no older than
  300 s (sudo mode, `AuthSession::createdAt`). Behat has `SudoModeContext` to age the session of a scenario.
- Existing second factor check: `TwoFactorCodeValidator::verifyAndConsumeOrFail()` (TOTP with replay guard, or a
  recovery code).
- The GraphQL `updateUser` operation is not covered by `ApiRateLimitGraphQlResolver`; REST PATCH/PUT use the
  `user_update` limiter.

## Reused

- Sudo-mode window and message ("Re-authentication required.") from the recovery-code handler.
- `TwoFactorCodeValidator`, `PasswordHasherInterface`, session revocation logic of `UpdateUserCommandHandler`.
- Token handling pattern of `PasswordResetToken` (hash stored, plaintext only in the mail).

## Not available yet

- #477 (confirmation token bound to the e-mail being confirmed) and #528 (link in the confirmation message) are
  open. The e-mail change flow below carries its own tokens that are bound to the request by construction and
  mailed as links, so it does not depend on either.
