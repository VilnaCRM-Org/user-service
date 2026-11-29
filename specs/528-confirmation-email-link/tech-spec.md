# Tech spec: confirmation link in the e-mail confirmation message (#528)

Delivery scale: QUICK. No endpoint, schema, event or contract change; one subscriber, one new
template, two translation catalogs, tests and docs (under 10 files). It depends on #537
(`claude/fix-main-ci`) and #541 (`FrontendUrlFactory`, `FRONTEND_BASE_URL`).

## Problem

`ConfirmationEmailSentEventSubscriber` sends only the translation "Your email confirmation token -
{ tokenValue }", rendered in an `<h1>` of `confirm.html.twig`. The reader has nothing to click.

## Fix

- Subscriber takes `FrontendUrlFactory` and builds `<FRONTEND_BASE_URL>/confirm-email?token=<urlencoded>`
  (path and host per the issue and its comment; the CRM page is still to be built).
- New template `templates/email/email_confirmation.html.twig`: translated title, message, one button,
  the link as text, 24-hour lifetime (`RedisTokenRepository::EXPIRES_AFTER_IN_SECONDS`). The raw token
  is not printed; only the link carries it.
- `confirm.html.twig` stays as it is: `PasswordResetConfirmedEventSubscriber` and
  `PasswordChangedEventSubscriber` use it and must hold no link. Its copy gaps are #349.
- `email.confirm.text` now carries `{ confirmationUrl }`; new `email_confirmation.*` keys in `en`, `uk`.
- Opening the link confirms nothing: user-service serves no `/confirm-email` route; confirming stays
  an explicit `confirmUser` / `PATCH /api/users/confirm`. Logging is unchanged (address only).

## AC to test mapping

| AC                                                                         | Test                                                                                                                                                                                               |
| -------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| One button and one text link to `/confirm-email?token=` with encoded token | `ConfirmationEmailSendEventSubscriberTest` (unit, exact URL); `ConfirmationEmailTemplateTest::testConfirmationTemplateHoldsButtonAndTextLink`; integration subscriber test asserts the context URL |
| After registration, e-mail change and resend                               | All three dispatch `ConfirmationEmailSentEvent`, handled by this one subscriber                                                                                                                    |
| Token from link confirms; GET changes nothing                              | Unchanged `confirmUser` / PATCH flow (existing Behat); no route added                                                                                                                              |
| Translated in `en` and `uk`, no hard-coded string                          | `ConfirmationEmailTemplateTest::testConfirmationTemplateIsTranslatedToUkrainian`                                                                                                                   |
| Password e-mails unchanged, no link                                        | `ConfirmationEmailTemplateTest::testPasswordNotificationTemplateHoldsNoLink`                                                                                                                       |
| Link and token not logged                                                  | Subscriber logs only the address (unit test asserts the exact log line)                                                                                                                            |

Behat: no step reads the token from the e-mail (tokens come from the repository), so none change.

## Impact list

Subscriber, new template, `translations/messages+intl-icu.{en,uk}.yaml`, 3 test files,
`docs/advanced-configuration.md`. No OpenAPI/GraphQL/workspace.dsl change.

## Open questions

- The `/confirm-email` path and `token` parameter come from the issue; the CRM page does not exist yet.

## Readiness self-check

- Issue open, AC testable: PASS. Layering (Application only): PASS. No new directory: PASS. Verdict: PASS.
