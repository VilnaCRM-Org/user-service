# Research (issue #515)

- `User.yaml` declares `Query` (user), `QueryCollection` (users, provider
  `UserCollectionProvider`) and custom mutations whose resolvers are autowired.
- API Platform `ResolverProvider` calls the tagged resolver after `ReadProvider`;
  with `read: false` the item is `null`, and a `null` result is accepted.
- `QueryItemResolverInterface::__invoke` returns `object` (non-null), so a nullable
  resolver is registered through the `api_platform.graphql.resolver` tag.
- Behat GraphQL executor sent only the Bearer header; cookie support added via
  `Request::create` cookies so the cookie AC is provable.
- Load-test pattern: one K6 script per GraphQL operation, config entry in
  `config.json.dist` / `config.prod.json`, and memory-test inventory lists.
