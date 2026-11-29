# PRD: `meUser` query (issue #515)

## Functional requirements

- FR-1: `query { meUser { id email initials confirmed } }` with a valid Bearer
  token for user U returns U; `id` equals `/api/users/<uuid>` as returned by
  `user(id:)`.
- FR-2: the `__Host-auth_token` cookie instead of the header gives the same result.
- FR-3: without a token the response is HTTP 200 with an authorization error and
  no user data (same as `users`).
- FR-4: a token whose user no longer exists is rejected with HTTP 401 (`Authentication required.`) by the authenticator; the resolver's `null` branch is a defensive guard.
- FR-5: `users`, `user(id:)` and their `security` expressions are unchanged.
- FR-6: `.github/graphql-spec/spec` declares `meUser`.

## Non-functional requirements

- NFR-1 Security: identity is taken only from `Security::getUser()`; the query
  takes no arguments, so no IDOR is possible.
- NFR-2 Architecture: Application-layer resolver, Domain untouched, Deptrac clean.
- NFR-3 Performance: one by-id read; K6 scenario `graphQLGetCurrentUser`.
- NFR-4 Compatibility: additive schema change only.
- NFR-5 Quality: 100% unit coverage of the resolver, Infection-friendly branches.

## Acceptance criteria to tests

| AC   | Test                                                                                                                                |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------- |
| FR-1 | Behat "Getting the current user with a Bearer token", "... same id as the user query"; unit `testInvokeReturnsTheAuthenticatedUser` |
| FR-2 | Behat "Getting the current user with the session cookie"                                                                            |
| FR-3 | Behat "Unauthenticated GraphQL current user query returns authorization error"                                                      |
| FR-4 | Behat "... rejected when the token's user no longer exists" (401); unit `testInvokeReturnsNullWhenTokenUserNoLongerExists`          |
| FR-5 | existing scenarios untouched; no edits to `users`/`user` operations                                                                 |
| FR-6 | spec snapshot diff (`meUser: User`)                                                                                                 |
