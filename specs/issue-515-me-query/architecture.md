# Architecture notes: `meUser` query (issue #515)

- Operation: `GraphQl\Query` named `me` on the `User` resource in
  `config/api_platform/resources/User.yaml`, `security: is_granted('ROLE_USER')`,
  `args: {}`, `read: false`. API Platform exposes it as `meUser`.
- Resolver: `App\User\Application\Resolver\AuthenticatedUserQueryResolver`
  (Application layer), reads `Security::getUser()` like
  `UserCollectionProvider::ownRecords`, loads the record through
  `GetUserQueryHandlerInterface`, returns `null` for a missing user.
- It does not implement `QueryItemResolverInterface` because that interface
  returns a non-nullable `object`; it is tagged `api_platform.graphql.resolver`
  in `config/services.yaml` so the resolver locator finds it and `null` is allowed
  (`ResolverProvider` accepts a null item).
- The `User` type is untouched, so the parallel #525 change (`twoFactorEnabled`)
  merges cleanly. No new directories, no Domain change, no `workspace.dsl` change
  (no new component relationship: the resolver uses existing ports).
- Cookie authentication needs no code: the existing DualAuthenticator handles it.
