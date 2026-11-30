# Architecture notes (#525)

Field-level change only; no new class, directory, layer or dependency (workspace.dsl unchanged).

- `config/serialization/User.yaml`: `twoFactorEnabled` joins the `output` group, so the
  existing normalization context serializes `User::isTwoFactorEnabled()`.
- `config/api_platform/resources/User.yaml`: top-level `properties` (keyed by class; nested under the resource API Platform ignores it) `twoFactorEnabled.security`
  uses API Platform's property-level security (`AbstractItemNormalizer::canAccessAttribute`),
  with the same expression as the item operations:
  `is_granted('ROLE_USER') and object.getId() == user.getId().__toString()`.
  It applies to REST and GraphQL alike and adds no code outside configuration.
- GraphQL type is `Boolean` (nullable): API Platform forces fields with property-level security nullable. A non-owner who reaches a User object and selects the field gets null, no error.
- OpenAPI: the generated `User-output`, `User.graphql-output` and `User.jsonld-output` components
  and the hand-written response factories for `User returned`, `User updated` and `Users returned`
  (owner-only responses) list the field. `User created` / batch responses do not (not owner-readable).

Coordination with #515: `me` returns the same User type, so it picks the field up unchanged.
