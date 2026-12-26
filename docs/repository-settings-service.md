# Repository settings of this service

The jobs that this service adds to the workflows of the template. [`repository-settings.md`](repository-settings.md) is synchronised from the template and lists the others.

| Job | Workflow | Required check | What it does |
| --- | --- | --- | --- |
| `tests` (check name `Tests and coverage`), step `Schema compatibility` | `tests.yml` | yes | On a pull request that changes `migrations/`, runs `make schema-compat`: the integration tests of the merge base (all but those of `xtask`) against the new schema (FR-9) |

## Why `schema-compat` should be required

It is the only check that runs the deployed code against the new schema (FR-9): `migration-lint` reads the SQL and cannot tell whether the old code still works. A red job that is not required does not stop the merge, and the deployment then runs the migration under the old pods. It is a step of the required job `tests`, which has the database and the build; a pull request that does not change `migrations/` skips the step.

## The callers of the shared workflows

`service-ci.yml` gives the check `release / Release shape`. Make it a required check after its first run: it runs from the first pull request after the file is on `main`. `publish.yml` runs on a push to `main` and does nothing until `USER_SERVICE_PUBLISH_ENABLED` is `true`, and then waits for the required checks of the commit and refuses without a recent green soak; its secrets belong in the Environment `publish`, never in the repository. See [platform.md](platform.md#workflow-callers).
