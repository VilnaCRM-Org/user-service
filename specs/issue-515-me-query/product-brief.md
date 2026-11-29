# Product brief: `meUser` query (issue #515)

## Problem

A client holding an access token cannot read the user it belongs to. The sign-in
payload carries no user id, the id lives only in the token `sub` claim, and the
workaround `users(first: 1)` depends on `UserCollectionProvider` scoping the
collection to the caller (the #320 fix). Any future widening of that collection
(admin listing, service role) would silently return another user.

## Audience and use cases

- CRM User Settings page: load name, e-mail, confirmation state and the user IRI
  for `updateUser` / `resendEmailToUser`.
- Any client that wants to record who signed in without decoding the token.

## Scope

In: a GraphQL query returning the authenticated user, contract snapshot, tests,
load scenario, docs.
Out: REST counterpart (the issue asks for GraphQL only), `AuthPayload.userId`
(marked optional in the issue; deferred to keep the change small and avoid
reshaping types touched in parallel by #525), reshaping the `User` type.

## Delivery scale

FULL: new GraphQL operation and contract snapshot change.
