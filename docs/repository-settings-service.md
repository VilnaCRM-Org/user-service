# Repository settings of this service

The jobs that this service adds to the workflows of the template. [`repository-settings.md`](repository-settings.md) is synchronised from the template and lists the others.

| Job | Workflow | Required check | What it does |
| --- | --- | --- | --- |
| `schema-compat` (check name `Schema compatibility`) | `service.yml` | yes, to be set by a maintainer | On a pull request that changes `migrations/`, runs `make schema-compat`: the integration tests of the merge base (all but those of `xtask`) against the new schema (FR-9) |

## Why `schema-compat` should be required

It is the only check that runs the deployed code against the new schema (FR-9): `migration-lint` reads the SQL and cannot tell whether the old code still works. A red job that is not required does not stop the merge, and the deployment then runs the migration under the old pods. The job reports success on a pull request that does not change `migrations/`, because its steps are skipped, so requiring it does not block other pull requests.
