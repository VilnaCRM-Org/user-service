# PRD: expose twoFactorEnabled on the User type for the signed-in owner (#525)

## Problem

No query returns whether the signed-in user has 2FA enabled. `User` exposes `id`, `confirmed`,
`email`, `initials`; the status appears only in the `signInUser` / `completeTwoFactorUser`
payloads. A settings page opened in a new tab or after token renewal cannot choose between
"set up 2FA" and "2FA is on".

## Functional requirements

- FR-1: `User` exposes `twoFactorEnabled: Boolean` (nullable in GraphQL, null for non-owners) on REST (`GET /api/users/{id}`,
  `GET /api/users`, PATCH/PUT responses) and GraphQL (`user`, `users`, `update`).
- FR-2: The value equals the stored state, before and after enabling and disabling 2FA.
- FR-3: The field is readable by the owner only; no other principal can read it.
- FR-4: `.github/graphql-spec/spec` and `.github/openapi-spec/spec.yaml` reflect the field.

## Non-functional requirements

- NFR-1 (security/privacy): defense in depth. Operation-level `security` already restricts
  item reads to the owner and the collection provider returns only the caller's record; the
  new field adds a property-level guard so it cannot leak through any other path
  (for example the `create` mutation response of an authenticated caller).
- NFR-2 (compatibility): additive change, no existing field changes.
- NFR-3 (quality): 100% coverage, Infection MSI 100, existing quality gates unchanged.

## Out of scope

The `me` query (#515, implemented in parallel; it reuses this field through the User type).
