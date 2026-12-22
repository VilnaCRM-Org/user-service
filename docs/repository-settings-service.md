# Repository settings of this service

The jobs that this service adds to the workflows of the template. [`repository-settings.md`](repository-settings.md) is synchronised from the template and lists the others.

| Job | Workflow | Required check | What it does |
| --- | --- | --- | --- |
| `schema-compat` | `service.yml` | no | On a pull request that changes `migrations/`, runs `make schema-compat`: the integration tests of the merge base against the new schema (FR-9) |
