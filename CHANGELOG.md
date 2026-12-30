# Changelog
All notable changes to this project will be documented in this file. See [conventional commits](https://www.conventionalcommits.org/) for commit guidelines.

- - -
## v2.22.0 (2026-12-30)

### Features

- **#573:** serve from the database when Valkey is away (#668) (8ca86e4)


- - -

## v2.21.0 (2026-12-30)

### Features

- **#573:** record the consent at sign-up and limit the confirmation mails (#664) (12045d9)


- - -

## v2.20.1 (2026-12-30)

### Bug Fixes

- **#573:** let an older release accept the migrations of a newer one (#666) (b69c9f3)


- - -

## v2.20.0 (2026-12-29)

### Features

- **#573:** check the way through the API gateway after each release in test (#662) (4e252a9)


- - -

## v2.19.1 (2026-12-29)

### Bug Fixes

- **#654:** count the failed Valkey calls and outlast short freezes in prod (#660) (d65ddd2)


- - -

## v2.19.0 (2026-12-29)

### Features

- **#573:** register the routes in the API gateway at the end of each release (#656) (8bf377f)


- - -

## v2.18.2 (2026-12-28)

### Bug Fixes

- **#573:** try a timed-out Sentinel connection again (#655) (5fc0df0)


- - -

## v2.18.1 (2026-12-28)

### Bug Fixes

- **#573:** give the Valkey connection time for one lost DNS packet (#649) (fb207cb)


- - -

## v2.18.0 (2026-12-28)

### Features

- **#573:** sign the access tokens with a new key pair (#651) (fd3a210)


- - -

## v2.17.1 (2026-12-28)

### Bug Fixes

- **#573:** give the migrate and gate Jobs a new name per release (#646) (2fe9142)


- - -

## v2.17.0 (2026-12-27)

### Features

- **#573:** propose the availability record of user-service (#643) (51e487b)


- - -

## v2.16.1 (2026-12-27)

### Bug Fixes

- **#573:** let the gate jobs of the test environment pass (#644) (7d593f8)


- - -

## v2.16.0 (2026-12-27)

### Features

- **#573:** prepare the switch-on values for test and production (#642) (6eeb0a4)


- - -

## v2.15.0 (2026-12-27)

### Features

- **#573:** make the service ready for the platform (library 0.12.0) (#637) (5107469)


- - -

## v2.14.2 (2026-12-27)

### Bug Fixes

- **#618:** port the consumer and outbox fixes of the template (#638) (bbca9f3)


- - -

## v2.14.1 (2026-12-27)

### Bug Fixes

- **#621:** report the database healthy only when it accepts connections (#635) (44da10c)


- - -

## v2.14.0 (2026-12-26)

### Features

- **#621:** keep the API ready during a Kafka outage (#633) (2f5caea)


- - -

## v2.13.0 (2026-12-26)

### Features

- **#573:** finish the open code of epic E14 (#630) (287e20e)


- - -

## v2.12.0 (2026-12-26)

### Features

- **#621:** add stricter request limits (#631) (b291477)


- - -

## v2.11.1 (2026-12-26)

### Bug Fixes

- **#621:** close the last follow-ups of the Rust rewrite (#629) (6067874)


- - -

## v2.11.0 (2026-12-25)

### Features

- **#573:** make the service ready for the test cluster (#627) (5669d25)


- - -

## v2.10.2 (2026-12-23)

### Bug Fixes

- **#621:** keep a stopped worker visible on the dashboard (#628) (62726c0)


- - -

## v2.10.1 (2026-12-23)

### Bug Fixes

- **#621:** close the last account and operations follow-ups (#626) (f636003)


- - -

## v2.10.0 (2026-12-23)

### Features

- **#621:** rewrite user-service in Rust for the Kubernetes stack (#622) (da5cdfd)

### Bug Fixes

- **#621:** order account changes and keep index builds alive (#625) (cb9244e)
- **#621:** close the follow-up gaps of the Rust rewrite (#624) (74deffa)


- - -


Releases from v2.9.0 on are documented in [GitHub Releases](https://github.com/VilnaCRM-Org/user-service/releases).

# [0.8.0](https://github.com/VilnaCRM-Org/user-service/compare/v0.7.0...v0.8.0) (2026-02-04)

## Features

- migrate database from MariaDB to MongoDB with Doctrine ODM ([#242](https://github.com/VilnaCRM-Org/user-service/issues/242)) ([73d0012](https://github.com/VilnaCRM-Org/user-service/commit/73d0012dc155c7bc4a3fab03589b114ead61159b))

# [0.7.0](https://github.com/VilnaCRM-Org/user-service/compare/v0.6.0...v0.7.0) (2026-01-24)

## Features

- add cache-management Skill Production-Grade Caching with Policies, Invalidation & Testing ([#236](https://github.com/VilnaCRM-Org/user-service/issues/236)) ([9cf4450](https://github.com/VilnaCRM-Org/user-service/commit/9cf445050f25a91ce62e3a306da8bc141e4cf05d))

# [0.6.0](https://github.com/VilnaCRM-Org/user-service/compare/v0.5.0...v0.6.0) (2026-01-22)

## Features

- add observability metrics and AWS EMF integration ([#240](https://github.com/VilnaCRM-Org/user-service/issues/240)) ([9a95f49](https://github.com/VilnaCRM-Org/user-service/commit/9a95f490380ad7d2f5d8bdfe4ebd6ae6a0505604))

# [0.5.0](https://github.com/VilnaCRM-Org/user-service/compare/v0.4.0...v0.5.0) (2026-01-18)

## Features

- add openapi development skill ([#235](https://github.com/VilnaCRM-Org/user-service/issues/235)) ([ec4c922](https://github.com/VilnaCRM-Org/user-service/commit/ec4c922f8adb72899a1c702455887e55ac40a6a7))

# [0.4.0](https://github.com/VilnaCRM-Org/user-service/compare/v0.3.0...v0.4.0) (2026-01-14)

## Features

- add Query Performance Analysis skill with examples and documentation updates ([#233](https://github.com/VilnaCRM-Org/user-service/issues/233)) ([4c6ab14](https://github.com/VilnaCRM-Org/user-service/commit/4c6ab144ee474f0a1cba59f2a2914752d44c6fa2))

# [0.3.0](https://github.com/VilnaCRM-Org/user-service/compare/v0.2.0...v0.3.0) (2026-01-13)

## Features

- add structurizr-architecture-sync skill ([#234](https://github.com/VilnaCRM-Org/user-service/issues/234)) ([e16d043](https://github.com/VilnaCRM-Org/user-service/commit/e16d043ab98414aa89d97fb594662b519a6795e8))

- - -

Changelog generated by [cocogitto](https://github.com/cocogitto/cocogitto).
