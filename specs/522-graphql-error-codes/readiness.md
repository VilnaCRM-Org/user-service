# Implementation readiness: GraphQL error codes (issue #522)

Result: ready.

- Every FR/NFR maps to a story in `epics.md` and a test in the mapping table.
- No schema change: GraphQL errors are not part of the SDL, so `.github/graphql-spec/spec` and
  `.github/openapi-spec/spec.yaml` stay as they are.
- No new directory: normalizers in `Shared/Application/Normalizer`, resolver in
  `Shared/Application/Resolver`.
- Validation plan: `make unit-tests`, `make integration-tests`, `make behat`, `make psalm`,
  `make deptrac`, `make phpinsights`, `make infection`, then `make ci`.
