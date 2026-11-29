# PRD: profile changes without the current password (#518)

Delivery scale: FULL (new fields, three new GraphQL mutations, a new stored entity, an authentication policy
change on two interfaces).

## Security decision (maintainers' call, decided here and recorded for the PR)

| Change                                                                     | Proof required                                                                                     | Notes                                                                                                                                                                                                                                                                                                     |
| -------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `initials`                                                                 | Authenticated owner session only                                                                   | No password, no hash rewrite, no "password changed" e-mail, no session revocation.                                                                                                                                                                                                                        |
| `email`                                                                    | Sign-in no older than 300 s, plus a valid second factor when 2FA is enabled; **no password**       | Only _requests_ the change. The account keeps the old address until the new address confirms. Completing the change revokes **all** sessions and refresh tokens of the user (the confirm call has no session of its own), because the e-mail is a recovery identifier and an attacker may hold a session. |
| `newPassword` on an account whose password is known (`hasPassword = true`) | The **current password** (unchanged)                                                               | A missing or wrong current password gives "Old password is invalid". Other sessions are revoked as before.                                                                                                                                                                                                |
| `newPassword` on an account without a known password through `updateUser`  | **Rejected**                                                                                       | The account has no password to prove; the first password goes through `setPasswordUser`.                                                                                                                                                                                                                  |
| First password (`setPasswordUser`)                                         | Sign-in no older than 300 s, plus the second factor when enabled; only while `hasPassword = false` | Hashes with the `Password` policy, sends "password changed", revokes other sessions.                                                                                                                                                                                                                      |
| A current password that is sent with any change                            | Always verified                                                                                    | Keeps today's "wrong password is rejected" behaviour even for an initials-only call.                                                                                                                                                                                                                      |
| Confirm / cancel an e-mail change                                          | A single-use token mailed to the new / old address                                                 | Public operations (the token is the proof); stored as SHA-256, valid 24 h.                                                                                                                                                                                                                                |

Why the "recent sign-in" is the proof for a social-only account: the session was created by a sign-in
(`AuthSession::createdAt`), the same sudo-mode window that already protects recovery-code regeneration. Social
sign-in is the only way such an account has authenticated, so a fresh session is a fresh social sign-in.

## Functional requirements

- FR-1 `updateUser` and `PATCH /api/users/{id}` accept a request without the current password; `password` is
  optional in GraphQL, `oldPassword` is optional on PATCH. PUT keeps requiring both passwords (it replaces the
  password too).
- FR-2 `twoFactorCode` is accepted by `updateUser`, PATCH, PUT and `setPasswordUser`.
- FR-3 An e-mail change sets `pendingEmail`, leaves `email`/`confirmed`/sign-in/password reset on the old address,
  mails a confirmation link+token to the **new** address and a notice with a cancel link+token to the **old** one.
  A newer request replaces an older pending one.
- FR-4 `confirmEmailChangeUser(token)` switches the address, marks it confirmed, clears `pendingEmail`, deletes the
  request and notifies the old address. It re-checks that no other account owns the address (409) and rejects an
  expired request (400).
- FR-5 `cancelEmailChangeUser(token)` clears `pendingEmail` and deletes the request; the account is unchanged.
- FR-6 `User.hasPassword` (Boolean!) and `User.pendingEmail` (String) are exposed to the owner. Accounts created
  by `OAuthUserFactory` start with `hasPassword = false`; `createUser`, password reset and any password change set
  it to true. Documents stored before this change read as `true` (see open questions).
- FR-7 `setPasswordUser(input: {id, newPassword, twoFactorCode})` per the table above.
- FR-8 Owner only: every changed or new owner operation keeps the `security` expression of `updateUser`.
- FR-9 The `user_update` limiter covers GraphQL `updateUser` and `setPasswordUser` (per user id); the token
  operations use the `email_confirmation` limiter (per IP).
- FR-10 REST PATCH keeps working: same policy, same handler.

## Non-functional requirements

- NFR-1 Security: no change of address, hash or `hasPassword` without the proof in the table; tokens never
  stored in clear; token operations expose only `id`.
- NFR-2 Reliability: the e-mail switch is idempotent (the request is deleted on use) and race-safe on the unique
  `normalizedEmail` index.
- NFR-3 Compatibility: GraphQL `password` becomes optional (additive); PUT contract only gains an optional field.
- NFR-4 Observability: `UserUpdated`, `PasswordChanged`, `AllSessionsRevoked`, `EmailChangeRequested` and
  `EmailChanged` events are published; the metrics subscriber counts completed changes.
- NFR-5 Quality gates unchanged (100 % coverage, Infection MSI 100, PHPInsights, Psalm, Deptrac).
