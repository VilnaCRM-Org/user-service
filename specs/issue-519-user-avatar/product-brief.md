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

| Topic            | Decision                                                                                                                                                                                              | Reason                                                                                      |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Upload transport | REST multipart `POST /api/users/{id}/avatar`, `DELETE` to remove                                                                                                                                      | maintainer decision (2026-11-27 comment); no GraphQL multipart needed                       |
| Storage          | Domain port `AvatarStorageInterface`; production adapter `S3AvatarStorage` (AWS S3 or any S3-compatible store via `AVATAR_S3_ENDPOINT`) behind a CDN; `LocalFilesystemAvatarStorage` for dev and test | the maintainer comment decides "S3 behind a CDN"; the user confirmed it                     |
| Delivery         | `AVATAR_PUBLIC_BASE_URL` (the CDN origin) + key prefix + key                                                                                                                                          | the CDN serves images, not the API; `GET /api/avatars/{key}` stays for the local driver     |
| Image processing | PHP `gd` extension (new `ext-gd` requirement), no new Composer package                                                                                                                                | no image library is installed; GD is bundled with PHP, covers JPEG/PNG/WebP and re-encoding |
| GraphQL          | `avatarUrl` field and `removeAvatarUser` mutation                                                                                                                                                     | upload over GraphQL would need the multipart request spec; REST is the decided transport    |

## Success criteria

The six acceptance criteria of the issue, proven by Behat (see `prd.md`).

## Open questions for the maintainers

1. (Resolved) Storage backend: S3 behind a CDN, as the issue comment says; the user confirmed it.
2. Is a public, unauthenticated read of `/api/avatars/{key}` acceptable? Keys are 128-bit random
   and change with every upload, so URLs cannot be guessed, but anyone who holds a URL can load it.
3. EXIF orientation is not applied before cropping (phone photos taken in portrait may be rotated).
   Apply it in a follow-up if the CRM crop step does not already do it?
