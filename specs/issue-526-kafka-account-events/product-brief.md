# Product brief: account notification events for notification-service

Issue: VilnaCRM-Org/user-service#526. Depends on: #536 (company Kafka bus; not done), notification-service#16, #22, #25.
Scale: FULL (cross-service event contract, new infrastructure dependency, domain event change).

## Problem

The CRM notification bell is served by notification-service from the company Kafka bus. user-service changes
a user's account (password, e-mail, name, 2FA, sessions) but publishes nothing that notification-service can read.

## Goal

For each account change, publish exactly one notification event, addressed to the account owner, in the
notification-service envelope, without any secret or e-mail address, so that a retry never creates a duplicate
notification and a broker outage never fails the user's request.

## Users and value

- The account owner sees "your password was changed" and similar entries in the bell, also for changes made
  from another session (security awareness).
- notification-service gets a stable, documented producer; the platform team gets a template for core-service.

## Scope

In: the seven notification types, the envelope and id rules, the Kafka producer, queueing with retries, configuration for
Kubernetes, local broker, tests, documentation, architecture model, the two domain event additions the issue asks for.

Out: notification history, unread counts, mark-as-read, delete (notification-service#17); real-time delivery (#16);
authorization of subscriptions (gateway/IAM); moving the other SQS flows and the domain events to Kafka (#536);
registering the types in notification-service (#22); editing notification-service.

## Success metrics

- 100 % of the seven changes produce one envelope that passes the notification-service parser rules (contract test).
- 0 envelopes contain an e-mail address, password, token or code (unit, contract and Behat tests).
- A broker outage produces no failed request (integration test) and no lost message within about 20 minutes of retries.

## Assumptions

> Assumption: the type names `user.account.password_changed`, `user.account.email_changed`, `user.account.name_changed`, `user.account.two_factor_enabled`,
> `user.account.two_factor_disabled`, `user.account.all_sessions_revoked`, `user.account.password_reset` are accepted by notification-service; they follow the
> `user.account.*` family of the producer contract (notification-service PR #35) and the example in the issue comment (`user.account.password_changed`).
>
> Assumption: `userId` is an envelope member (as #16 and #22 specify), not a member of `data`.
>
> Assumption: "full name" in the issue is the `initials` field of the user; there is no other name field.
