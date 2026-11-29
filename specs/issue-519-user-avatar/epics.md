# Epics and stories: profile photo (avatar) for users (#519)

## Epic 1: store and serve a profile photo

### Story 1.1: domain and storage port

As a maintainer I want a storage port so that the backend can change without touching handlers.

- AC: `AvatarStorageInterface`, normalizer and URL resolver contracts exist; `User` keeps the key.
- Tests: `UserAvatarTest`, `LocalFilesystemAvatarStorageTest`, `FailSafeAvatarStorageTest`.

### Story 1.2: validate and re-encode uploads

As a user I want my photo checked and cleaned so that private metadata never leaves the service.

- AC: content-based type check, size and dimension limits, EXIF stripped, 512x512 WebP.
- Tests: `GdAvatarImageNormalizerTest`, Behat "Bad files are rejected".

### Story 1.3: upload, replace, remove

As the owner I want to change my photo over REST and remove it over REST or GraphQL.

- AC: FR-1 to FR-6; owner only; limiter.
- Tests: processors, handlers, resolver, Behat upload/replace/remove/owner scenarios.

### Story 1.4: serve and expose

As a client I want `avatarUrl` and an image URL with safe headers.

- AC: FR-4, FR-8; nullable on REST and GraphQL.
- Tests: `AvatarControllerTest`, Behat serving and GraphQL scenarios.

### Story 1.5: clean-up and operations

As an operator I want no orphans and clear deployment instructions.

- AC: FR-2, FR-3, FR-7, FR-9; PVC and CSP documented.
- Tests: `DeleteUserCommandHandlerTest`, Behat deletion scenario, `docs/user-avatars.md`.
