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
