# Architecture notes (#518)

## Layers

- Domain
  - `User`: `hasPassword` (default true), `pendingEmail`; `update()` now _requests_ an e-mail change and only
    hashes a password when the caller supplies a hash; `setInitialPassword()`, `completeEmailChange()`,
    `cancelEmailChange()`, `isEmailChange()`, `markPasswordAsUnknown()`.
  - `EmailChangeRequest` entity (SHA-256 of both tokens, user, old/new address, 24 h expiry),
    `EmailChangeRequestRepositoryInterface`, `EmailChangeRequestFactory`.
  - Events: `EmailChangeRequestedEvent` (new), `EmailChangedEvent` (now "completed"), factories.
  - Exceptions: `PasswordAlreadySetException` (409), `EmailChangeTokenNotFoundException` (404),
    `EmailChangeTokenExpiredException` (400).
  - `UserUpdate`: `newPassword`/`oldPassword` nullable, `twoFactorCode`, `changesPassword()`.
- Application
  - `StepUpAuthenticationValidator` (recent sign-in + second factor), reused by recovery-code regeneration.
  - `UpdateUserAuthorizationValidator` (the proof table), `OtherSessionsRevoker` (extracted from the handler).
  - Commands/handlers/factories/resolvers/inputs: `SetPassword`, `ConfirmEmailChange`, `CancelEmailChange`.
  - Subscribers: `EmailChangeRequestedEventSubscriber` (issues tokens, stores the request, mails both addresses),
    `EmailChangedEventSubscriber` (notifies the old address).
- Infrastructure: `MongoDBEmailChangeRequestRepository`, ODM mappings (`hasPassword`, `pendingEmail`,
  `email_change_requests`), GraphQL rate-limit targets.

## Flow: e-mail change

1. `updateUser` -> `UpdateUserAuthorizationValidator` (step-up) -> `User::update` sets `pendingEmail`, emits
   `EmailChangeRequested` + `UserUpdated`.
2. Subscriber stores the request (tokens hashed) and mails the new address (confirm) and the old address (cancel).
3. `confirmEmailChangeUser` -> `ConfirmEmailChangeCommandHandler` -> `User::completeEmailChange`, emits
   `EmailChanged` (old address notified) + `UserUpdated`.

## Data

MongoDB, no migration: ODM leaves the property default (`hasPassword = true`, `pendingEmail = null`) for
documents without the new fields. The `email_change_requests` collection is created on first write; its indexes
are in the mapping (`cancellationTokenHash` unique, `userID`, `expiresAt`).

## Decisions

- Tokens are generated in the subscriber (not the event) so they never travel through the event store.
- Confirm/cancel are public because the token is the proof; they return only `id` (`deleteMutationOutput`).
- Load tests for `updateUser`/`replaceUser` stop changing the e-mail (a long run outlives the 300 s window).
