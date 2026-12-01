# Implementation readiness: profile photo (avatar) for users (#519)

Delivery scale: FULL (new endpoints, new field, contract changes, new storage port).

| Check                        | Result                                                                                                                                                                       |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Acceptance criteria testable | yes, each maps to a Behat scenario (see `prd.md`)                                                                                                                            |
| Storage decision             | S3 behind a CDN (maintainer comment, confirmed by the user): `S3AvatarStorage` on the installed AWS SDK, selected by `AVATAR_STORAGE_DRIVER`; local adapter for dev and test |
| New dependencies             | `ext-gd` only (PHP extension), justified in `architecture.md`                                                                                                                |
| Architecture rules           | Deptrac 0 violations; Domain free of framework; no new class-type directories                                                                                                |
| Contracts                    | OpenAPI and GraphQL snapshots updated by hand, regenerate in CI environment                                                                                                  |
| Security                     | content-based type check, limits, metadata stripped, server-side keys, owner-only, limiter, safe headers                                                                     |
| Backward compatibility       | additive only                                                                                                                                                                |
| Known gaps                   | optional provider-picture import, size variants, EXIF orientation                                                                                                            |
| Environment                  | no Docker locally: Behat, Infection, Psalm and full CI are left to GitHub CI / QA stage                                                                                      |

Readiness: GO.
