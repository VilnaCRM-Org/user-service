# PRD: profile photo (avatar) for users (#519)

## Functional requirements
| ID | Requirement |
| --- | --- |
| FR-1 | `POST /api/users/{id}/avatar` accepts `multipart/form-data` with one file part `avatar`, stores the re-encoded image and answers `200` with the user including `avatarUrl`. |
| FR-2 | A second upload replaces the first and deletes the previous object. |
| FR-3 | `DELETE /api/users/{id}/avatar` sets `avatarUrl` to `null`, deletes the object and answers `204` (also when there was none). |
| FR-4 | `User.avatarUrl` is a nullable string on REST (`output` group) and on the GraphQL `User` type. |
| FR-5 | Upload and removal are owner-only: another user gets `403`, no token gets `401`. The GraphQL `removeAvatarUser` mutation uses the same expression. |
| FR-6 | Bad files get `422` and nothing is stored: oversized, non-image, bytes that do not match JPEG/PNG/WebP, too small or too large dimensions, missing file part. |
| FR-7 | Deleting the user deletes the stored photo. |
| FR-8 | Stored images are served publicly with `Content-Type: image/webp`, `nosniff` and immutable cache headers. |
| FR-9 | The CDN serving origin, the S3 bucket and the driver settings are documented for deployment (`docs/user-avatars.md`). |
| FR-10 | OpenAPI and GraphQL contract snapshots and Behat scenarios cover the change. |

## Non-functional requirements
| ID | Requirement | Realisation |
| --- | --- | --- |
| NFR-1 Security (input) | Detect type by content, enforce size and dimension limits, no user-controlled path. | `GdAvatarImageNormalizer`, server-side key `[a-f0-9]{32}.webp`, key pattern checked again in the adapter |
| NFR-2 Privacy | Strip EXIF/GPS and all metadata. | decode, centre-crop, re-encode to 512x512 WebP; EXIF fixture proves it |
| NFR-3 Abuse | Per-user rate limit on REST and GraphQL, configured like `user_update`. | limiter `user_avatar` (5 per minute), `ApiRateLimitUserAvatarResolver` + GraphQL resolver entry |
| NFR-4 DoS | Reject huge bodies early. | body-size listener allows `AVATAR_MAX_BYTES` + 1 MiB on the upload route only (`413` above), PHP limits 3M/4M, upload read capped at limit + 1 byte, pixel limit checked before decoding |
| NFR-5 Portability | S3 API only (AWS or compatible store), no new package. | `S3AvatarStorage` via the installed AWS SDK, driver by env, credentials from the SDK chain |
| NFR-6 Consistency | No orphan objects. | save before delete of the old object; the new object is removed when saving the user fails; clean-up failures are logged, never fatal |
| NFR-7 Architecture | Hexagonal, Domain framework free, no new ad-hoc directories. | contracts in `Domain/Contract`, adapters in `Infrastructure/Adapter`, listener in `Infrastructure/EventListener` |
| NFR-8 Backward compatibility | New nullable field and new operations only. | existing documents hydrate with `avatarKey = null` |
| NFR-9 Cache correctness | A new photo must show up at once. | `CachedUserRepository::save` invalidates `user.{id}` and the collection tag |
| NFR-10 Observability | Orphans are visible. | warning log `avatar.cleanup` with the key |

## Acceptance criteria to test mapping
| Acceptance criterion | Behat scenario in `features/user_avatar.feature` | Unit tests |
| --- | --- | --- |
| Upload works, URL serves re-encoded image without EXIF, replace deletes the old object | "The owner uploads a JPEG...", "PNG and WebP are accepted", "A second upload replaces the first..." | `GdAvatarImageNormalizerTest`, `UploadUserAvatarCommandHandlerTest`, `LocalFilesystemAvatarStorageTest` |
| Bad files rejected with 422, nothing stored | "An oversized file...", "Bad files are rejected..." (text, fake PNG, GIF, too small), "request without a file part" | normalizer tests, `AvatarUploadContentProviderTest` |
| Removal sets `avatarUrl` null and deletes the object | "Removal sets avatarUrl to null...", "Removing a missing photo is a no-op", GraphQL scenario | `RemoveUserAvatarCommandHandlerTest`, `UserAvatarRemoveProcessorTest`, `RemoveAvatarMutationResolverTest` |
| Owner only | "Another user cannot upload or remove...", "A caller without a token...", GraphQL non-owner scenario | `UserAvatarUploadProcessorTest`, `UserAvatarRemoveProcessorTest` |
| Deletion cleans up | "Deleting the user deletes the stored photo" | `DeleteUserCommandHandlerTest` |
| Serving origin documented | n/a (documentation) | `docs/user-avatars.md`, `.env` |
| Rate limit (task list) | "The photo limiter allows five changes...", GraphQL rate limit scenario | `ApiRateLimitRequestResolverAvatarLimitersTest`, `ApiRateLimitGraphQlResolverAvatarTest` |
| Safe serving headers | "The owner uploads a JPEG..." (headers), "Unknown and unsafe avatar keys" | `AvatarControllerTest`, `SecurityHeadersResponseListenerCacheableRouteTest` |
