# Documented deviations from the PHP service

A deviation is a place where the Rust service is deliberately stricter than the PHP one and no PHP Behat or
PHPUnit test asserts the PHP behaviour. Where a PHP test asserts it, the Rust service matches PHP and is not listed.

## Story 8.1: profile update and password change

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| `newPassword` is `""` | The empty string is hashed and stored. | 422 with the length violation. | A stored empty password is never intended; no PHP test covers it. |
| `email` or `initials` is `""` in the GraphQL mutation | Accepted. | 422 with the not-blank violation. | The REST form already refuses it; the two interfaces now agree. No PHP test covers it. |
| A GraphQL mutation without a principal | Depends on the resolver. | `Access Denied.` | The same text as the other mutations; no PHP test asserts another one. |

The 400 body of a wrong current password carries the catalogue key `error.invalid-password` as its detail, which the
translation step renders in the language of the request (`Old password is invalid`, `Старий пароль невірний`), as PHP
does (`features/user_localization.feature`, `features/graphql_error_codes.feature`).

## Story 8.2: e-mail change

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| A token of a request that a newer request replaced | The token is simply unknown (the old request row is deleted), so the answer is the not-found one. | 409 `EMAIL_CHANGE_SUPERSEDED` ("The e-mail change request was superseded.") when the account's change sequence moved on. | The Rust request row survives until it is taken, so the cause can be told apart; no PHP test covers it. |
| The address is taken between the check and the write | The unique index raises and the call fails with a server error. | The write is refused by the unique index of `users.email`, the settlement runs again as an address taken by another account and answers 409 `EMAIL_ALREADY_REGISTERED` with the pending address dropped. | The same answer as the check gives. |

The mails of an e-mail change are rendered in the default locale (`en`), as in PHP, where the event subscriber runs in
the worker without a request.

## Story 10.3: a failed passkey sign-in counts no failure toward the lockout

The epic text asks for the lockout to count failed passkey sign-ins. PHP does not: its passkey sign-in only reads `isLocked` and records no failure. The Rust rewrite follows PHP, so the passkey sign-in reads the lockout of the password sign-in and never counts toward it. The coordinator decided this on 2026-12-17.

## Text with the NUL character (U+0000)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| A string of a JSON body, a path parameter or a GraphQL string literal that holds U+0000 (`initials`, `displayName`, `label`, a token, a name inside a credential) | MongoDB stores the text as it comes, and no validator looks for the character, so the request succeeds. An e-mail address with it is refused by the `Email` constraint, as in Rust. | 422 problem with the violation `TEXT_CONTAINS_NUL` ("This value must not contain the null character.") that names the field. | PostgreSQL stores neither a `text` value nor a `jsonb` string with U+0000, so the write failed inside the database and the client got a bare 500. The API answers a validation error instead; no PHP test covers the input. |
| A `client_id` with U+0000 at the token endpoint | `invalid_client`. | `invalid_client` (unchanged: `ClientId` accepts letters, digits, `-`, `_` and `.` only). | The OAuth endpoints answer in the League format, not as a problem document. |

## Story 13.2: account notifications

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Social link and unlink | `SocialIdentityLinkedNotificationSubscriber` and its unlink twin send an e-mail to the owner; no `user.account.*` record exists. | One record `user.account.social_identity_linked` or `user.account.social_identity_unlinked` with `params.provider`, besides the e-mail. | The acceptance criteria of the story list the two changes among those that write a record. No PHP test asserts the absence; the codes are new, so notification-service ignores them until it knows them. |
| Where the record is built | `AccountNotificationEventSubscriber` queued a Messenger message in the request, after the flush. | The consumer of `user.events.v1` appends the record to the outbox, from where the relay publishes it. | The outbox replaces the Redis queue (no lost record between the save and the enqueue); the record, its id and its key are unchanged. |
