# Product brief: profile photo (avatar) for users (#519)

## Problem
Users cannot have a profile photo. The `User` entity, its serialization groups and the GraphQL
`User` type carry only id, e-mail, initials and the confirmation state. The CRM settings page
shows a decorative monogram and waits for this issue for upload, crop and removal.

## Goal
A user uploads, replaces and removes one profile photo. Every client reads it as the nullable
`User.avatarUrl` and falls back to the initials when it is `null`.

## Users and use cases
- The owner uploads a JPEG, PNG or WebP photo in settings, replaces it later, or removes it.
- The CRM shows the photo in its header and settings card (any client may load the public URL).
- Optional (out of scope here): start with the provider picture after Google/GitHub sign-up.

## Decisions
| Topic | Decision | Reason |
| --- | --- | --- |
| Upload transport | REST multipart `POST /api/users/{id}/avatar`, `DELETE` to remove | maintainer decision (2026-11-27 comment); no GraphQL multipart needed |
| Storage | Domain port `AvatarStorageInterface`, adapter writing files to a mounted volume (Kubernetes PVC) | the team is leaving AWS for Kubernetes; the maintainer comment names S3 + CDN, which the port allows as a follow-up adapter (see open questions) |
| Delivery | `AVATAR_PUBLIC_BASE_URL` + key; default is this service's public `GET /api/avatars/{key}` | works without a CDN; a CDN or ingress path only changes the variable |
| Image processing | PHP `gd` extension (new `ext-gd` requirement), no new Composer package | no image library is installed; GD is bundled with PHP, covers JPEG/PNG/WebP and re-encoding |
| GraphQL | `avatarUrl` field and `removeAvatarUser` mutation | upload over GraphQL would need the multipart request spec; REST is the decided transport |

## Success criteria
The six acceptance criteria of the issue, proven by Behat (see `prd.md`).

## Open questions for the maintainers
1. Storage backend: the issue comment decides "S3 behind a CDN". The team is moving to Kubernetes
   without AWS, so this change ships the volume-backed adapter behind the port. Should an
   S3-compatible adapter (MinIO or a cloud store, S3 API with a configurable endpoint) follow?
2. Is a public, unauthenticated read of `/api/avatars/{key}` acceptable? Keys are 128-bit random
   and change with every upload, so URLs cannot be guessed, but anyone who holds a URL can load it.
3. EXIF orientation is not applied before cropping (phone photos taken in portrait may be rotated).
   Apply it in a follow-up if the CRM crop step does not already do it?
