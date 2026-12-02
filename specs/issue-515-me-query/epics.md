# Epic and stories: `meUser` query (issue #515)

Epic: let a client read the signed-in user without decoding the token.

- Story 1: resolver + operation + service tag + spec snapshot (FR-1, FR-4, FR-6).
- Story 2: Behat for Bearer, cookie, unauthenticated, missing user, id parity
  (FR-1..FR-4) and unit tests for the resolver.
- Story 3: K6 scenario `graphQLGetCurrentUser`, memory-test inventory entries, docs.
