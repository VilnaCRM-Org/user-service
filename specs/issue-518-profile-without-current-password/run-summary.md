# Run summary (#518)

- Bundle directory: `specs/issue-518-profile-without-current-password`
- Delivery scale: FULL
- Subagent execution log: none (single implementation agent; review, QA and the FR/NFR gate follow separately)
- Validation rounds: self-check in `implementation-readiness.md`

## Open questions (safest option chosen)

1. Social accounts created before this change read `hasPassword = true` (no marker existed). Safe: they cannot use
   `setPasswordUser`, only the password reset flow. A backfill needs the social identity collection.
2. Is a sign-in no older than 300 s the right proof for a first password? Chosen: yes, same window as recovery codes.
3. REST endpoints for set-password / confirm / cancel are not added (the issue is GraphQL-only).
4. REST responses (`UserReturned` etc.) do not declare `hasPassword`/`pendingEmail` in the hand-written OpenAPI
   response schemas (no nullable support in the builder); the generated `User-output` schema does.
5. Link base: the mails use `API_BASE_URL` like password reset (#512 will move this to a frontend URL).
6. Existing GraphQL rate-limit mapping uses `confirmPasswordReset` while the real field is
   `confirmPasswordResetUser`; not touched here.
