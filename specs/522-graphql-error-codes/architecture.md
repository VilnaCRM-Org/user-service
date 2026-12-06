# Architecture notes: GraphQL error codes (issue #522)

## Decisions

1. **Code lives on the exception.** `DomainException::getErrorCode()` is abstract; each subclass
   has `public const ERROR_CODE`. The issue allows either an abstract method or a map; the method
   keeps the code next to the translation template and makes a missing code a compile error.
2. **Data lives on the exception.** `getErrorExtensions()` (default `[]`) lets
   `UserTimedOutException` expose `retryAt` without the normalizer knowing the type.
3. **Status map is a container parameter.** `domain_exception_to_status` in
   `config/services.yaml`, injected into `DomainExceptionNormalizer`. API Platform's per-resource
   `exceptionToStatus` is not reachable from a normalizer, so a unit test
   (`GraphQlErrorContractTest`) keeps the parameter equal to both resource files.
4. **Standard shape.** Normalizers start from `Error::jsonSerialize()` (the same array
   `FormattedError::createFromException()` builds, without a static call that PHPMD forbids), then
   override `message` and merge `extensions`.
5. **Decorate, do not replace, API Platform's normalizers** for validation and HTTP exceptions:
   `ValidationExceptionCodeNormalizer` and `HttpExceptionCodeNormalizer` wrap
   `api_platform.graphql.normalizer.validation_exception` / `.http_exception`, keeping their
   message, status, violations and priority (-780), and add the code. `autoconfigure: false`
   prevents a second `serializer.normalizer` tag at priority 0.
6. **General HTTP mapping.** `HttpExceptionErrorCodeResolver`: known message to code (the six
   two-factor messages from the issue comment), else status to code, else `CLIENT_ERROR` /
   `SERVER_ERROR`. Any exception other PRs add (for example a 409 on `confirmTwoFactorUser`)
   already gets a sensible code with no per-PR work.
7. **Normalizer precedence** (unchanged): app normalizers at priority 0 win over API Platform's
   at -780. `NotFoundExceptionNormalizer` (priority 0) handles `NotFoundHttpException`; the
   decorated HTTP normalizer handles every other `HttpExceptionInterface`.

## Layers

Domain: exception codes. Application: normalizers, resolver. No Infrastructure change, no
`workspace.dsl` change (no new component boundary or relationship).

## Risks

- Behat and the container wiring cannot run in the authoring sandbox (no Docker); CI decides.
