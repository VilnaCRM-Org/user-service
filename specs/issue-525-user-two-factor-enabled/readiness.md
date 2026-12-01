# Readiness check (#525)

- Delivery scale: FULL (new field on a public REST/GraphQL contract, snapshots change).
- AC testable: yes, each AC maps to a Behat scenario and a unit test (stories.md).
- Architecture impact: none (configuration only); no Deptrac or workspace.dsl change.
- Risks: GraphQL field is nullable (API Platform forces property-security fields nullable); non-owners get null, no error; snapshots
  were edited by hand because Docker/PHP 8.4 are unavailable locally, CI contract checks decide.
- Verdict: READY.
