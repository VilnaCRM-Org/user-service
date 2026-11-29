# Epics and stories: GraphQL error codes (issue #522)

## Epic 1: stable machine-readable GraphQL error codes

- Story 1.1: add `getErrorCode()` / `getErrorExtensions()` to `DomainException` and the ten
  subclasses; expose `retryAt` (FR-1, FR-2).
- Story 1.2: rebuild `DomainExceptionNormalizer` and `NotFoundExceptionNormalizer` on the standard
  error shape with code and status (FR-2, FR-3).
- Story 1.3: decorate API Platform's validation and HTTP exception normalizers; add
  `HttpExceptionErrorCodeResolver` (FR-4, FR-5).
- Story 1.4: publish `docs/graphql-error-codes.md`, link from `docs/api-endpoints.md` (FR-6).
- Story 1.5: unit tests (catalogue, status contract, normalizers, resolver) and Behat scenarios in
  `en` and `uk` (FR-7, NFR-2).

## Acceptance criteria to test mapping

| Criterion                               | Test                                                                                                             |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Wrong current password                  | `features/graphql_error_codes.feature` (en, uk); `DomainExceptionNormalizerTest`                                 |
| Unknown id: update, delete, resend      | `features/graphql_error_codes.feature`; `NotFoundExceptionNormalizerTest`                                        |
| Resend too soon with `retryAt`          | `features/graphql_error_codes.feature` (en, uk); `DomainExceptionCatalogueTest`, `DomainExceptionNormalizerTest` |
| Unknown confirmation token              | `features/graphql_error_codes.feature` (en, uk)                                                                  |
| Taken e-mail, validation                | `features/graphql_error_codes.feature` (en, uk); `ValidationExceptionCodeNormalizerTest`                         |
| Taken e-mail, `DuplicateEmailException` | `DomainExceptionNormalizerTest`, `DomainExceptionCatalogueTest` (race path, not reachable from Behat)            |
| Shape kept (`message`, `path`)          | Behat `the graphql error should have the path`; normalizer tests                                                 |
| Completeness enforced                   | `DomainExceptionCatalogueTest`, `GraphQlErrorContractTest`                                                       |
| Documentation                           | `GraphQlErrorContractTest::testEveryCodeIsDocumented`                                                            |
| HTTP-level (two-factor) codes           | `HttpExceptionErrorCodeResolverTest`, `HttpExceptionCodeNormalizerTest`, Behat 2FA scenarios                     |
