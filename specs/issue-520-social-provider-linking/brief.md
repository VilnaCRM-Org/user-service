---
stepsCompleted: [problem, users, scope]
bmalphCommand: create-brief
project_name: 'VilnaCRM User Service'
issue: 520
date: '2026-11-28'
---

# Product Brief - Social provider linking (#520)

## Problem

A provider is attached to an account only during sign-in, by e-mail match. A signed-in user
cannot link a provider with a different e-mail, cannot see which providers are linked, and
cannot unlink one.

## Users

Users with several sign-in methods; users who signed in only through a provider; the CRM
settings "Social networks" card (crm#330, follow-up).

## Outcome

- Link a provider explicitly, whatever its e-mail, bound to the signed-in user.
- See the linked providers with when they were linked and last used.
- Unlink a provider without ever locking the account out.

## Out of scope

- Changing sign-in auto-link by e-mail (#468).
- Password logic and the `hasPassword` exposure and setter (#518).
- The CRM user interface.

> Assumption: a recent sign-in (sudo mode, 5 minutes) plus the second factor when it is
> enabled (`StepUpAuthenticationValidator`) is required to start a link and to unlink, because
> both change how the account can be entered.
