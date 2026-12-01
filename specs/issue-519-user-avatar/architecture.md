# Architecture notes: profile photo (avatar) for users (#519)

## Layers

- Domain: `User` gets the persisted `avatarKey` and the derived, non-persisted `avatarUrl`
  (`changeAvatar`, `removeAvatar`, `exposeAvatarUrl`). Ports in `Domain/Contract`:
  `AvatarStorageInterface`, `AvatarImageNormalizerInterface`, `AvatarUrlResolverInterface`.
  Exceptions `InvalidAvatarException` (mapped to 422) and `AvatarStorageException`.
- Application: commands `UploadUserAvatarCommand` / `RemoveUserAvatarCommand` with factories and
  handlers, processors `UserAvatarUploadProcessor` / `UserAvatarRemoveProcessor` (REST),
  `RemoveAvatarMutationResolver` (GraphQL), `AvatarUploadContentProvider` (reads the multipart
  part), `AvatarKeyFactory`, `AvatarController` (public serving).
- Infrastructure: `GdAvatarImageNormalizer`, `S3AvatarStorage` (production), `S3ClientFactory`, `AvatarStorageFactory` (driver selection),
  `LocalFilesystemAvatarStorage` (dev and test),
  `FailSafeAvatarStorage` (decorator: clean-up never throws), `ConfiguredAvatarUrlResolver`,
  `AvatarUrlHydrationListener` (ODM `postLoad`).

## Flow

```
POST /api/users/{id}/avatar -> UserAvatarUploadProcessor
  -> load user, assert owner, read part (<= max+1 bytes)
  -> UploadUserAvatarCommand -> handler
       normalize (type/size/dimensions, re-encode) -> put(key) -> user.changeAvatar -> save
       -> delete(previous key)           (on save failure: delete(new key))
```

`DELETE` and the GraphQL mutation dispatch `RemoveUserAvatarCommand`: remove, save, delete object.
`DeleteUserCommandHandler` deletes the object after the user document was removed.

## Why these choices

- `avatarUrl` is derived from the key on every load because it depends on deployment
  configuration (CDN/ingress origin); storing it would pin the origin in the data.
- The public URL is key based, not user-id based: keys are random and rotate with each upload,
  so the URL cannot be guessed or enumerated and may be cached as immutable.
- GD instead of a new dependency: no imaging library is installed; `gd` is a PHP extension (added
  to `composer.json` `require`, the lock platform, and the Dockerfile) with JPEG/PNG/WebP support.
  Alternatives considered: `intervention/image` (extra dependency tree on top of GD/Imagick),
  `league/flysystem` (not needed for one adapter; the port keeps the door open).
- The body-size listener (64 KiB default) is relaxed for the upload route only, to the file limit
  plus 1 MiB of multipart overhead.
- `Cache-Control` for the serving route is exempted from the global `no-store` response listener;
  every other security header still applies.

## Impact surface

Config: `services.yaml`, `routes.yaml`, `security.yaml` (public GET), `rate_limiter.yaml`,
`api_platform/resources/User.yaml`, `serialization/User.yaml`, `doctrine/User/User.mongodb.xml`,
`.env`, `.env.test`, `Dockerfile`, `app.ini`, `composer.json`/`composer.lock` (`ext-gd` only).
Contracts: OpenAPI (new paths, `avatarUrl` in user responses and schemas), GraphQL (`avatarUrl`,
`removeAvatarUser`). Docs: `docs/user-avatars.md` and links. `workspace.dsl`: new components.

## Risks

- Hand-edited contract snapshots (no Docker here): regenerate with `make generate-openapi-spec` and
  `make generate-graphql-spec` and compare in CI.
- Storage is S3 behind a CDN (decision of the maintainer comment and the user). The bucket and CDN
  origin access are an operations task, documented in `docs/user-avatars.md`. The local volume
  adapter is for dev and test only, so no `ReadWriteMany` volume is needed in production.
- `GET /api/avatars/{key}` with the `s3` driver streams through PHP; production uses the CDN URL.
