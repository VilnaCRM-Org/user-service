# Run summary: account notification events (issue #526)

- Bundle directory: `specs/issue-526-kafka-account-events`
- Artifacts: `research.md`, `product-brief.md`, `prd.md`, `architecture.md`, `epics.md`, `implementation-readiness.md`
- Delivery scale: FULL (cross-service event contract, new extension, domain event changes)
- Process: the planning chain was written in one session by the implementing agent (the BMALPH assets under `_bmad/`
  are not present in this repository, so no subagent per phase was spawned); validation round: 1, readiness PASS.

## Open questions for notification-service (not edited here)

1. Register the seven `user.account.*` types with scope `user` in the registry of #22 and add conformance samples; run them in
   this repository's CI once the kit exists (replaces `AccountNotificationContractTest`'s hand-written rules).
2. Confirm `userId` as an envelope member and the matching rules of #16 for events with a `userId` and a subscription
   without one (this producer always sets it).
3. Confirm the `data` shape `{code, params?}` and the type names, or send the names it prefers.
4. Resolved by the producer contract (notification-service PR #35): all seven types live in the reserved `user.account.*` family, so they cannot collide with internal domain events such as `user.two_factor_enabled`.
5. Decided: `user.account.all_sessions_revoked` is suppressed when `revokedCount` is 0 and when the reason is `password_change`.
6. Decided: a confirmed password reset produces `user.account.password_reset`.
7. Whether the bus topic is `notifications` in every environment, and the SASL mechanism of the company bus (#536).

## Next steps

Review and QA stages of php-backend-sdlc; run the pipeline in Docker (Dockerfile build with rdkafka, `make start`,
`make ci`); pin and checksum the rdkafka PECL package.
