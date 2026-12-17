# Make targets of this service

The targets of `make/service.mk`: what this service adds to the template. Class, needs and the CI column mean what they mean in [`make-targets.md`](make-targets.md).

| Target | Class | Needs | In `make ci` | What it does |
| --- | --- | --- | --- | --- |
| `flags-lint` | HOST | none | no | Fail when a flag file has no default-off, a flag in use is removed or a step above 5 percent has no signed record |
| `integration-tests-pooler` | TOOL + HOST | database, test database, `pooler` | no | Run the integration tests through PgBouncer in transaction mode |
| `migration-lint` | HOST | none | no | Fail when a migration drops, renames, narrows a type or adds NOT NULL without a default |
| `pooler-safety` | HOST | none | no | Fail when SQL in the sources or migrations needs session state behind a transaction pooler |
| `routes-drift` | TOOL | none | no | Fail when `deploy/routes/user-service.json` differs from the routes that the router serves |

`pooler-safety` and `migration-lint` run `scripts/service/pooler-safety.py` and `scripts/service/migration-lint.py`, which take optional paths and print `file:line: reason` for every violation (exit status 1; 2 for an unknown path).

`flags-lint` runs `scripts/service/flags-lint.sh` (which calls `flags-lint.py`) on `deploy/flags/{test,prod}.yaml`, GO Feature Flag files that define `user-service.k8s-exposure`: off by default, with the QA cohort as a targeting rule and the ladder QA cohort, 1, 5, 25, 50 and 100 % in `metadata.exposureLadder`. It fails when a flag has no default-off rule, when the exposure flag or its ladder is missing, when a flag that the Rust sources read (`Flag::off("...")`) is defined in no deploy file, and when a rollout step above 5 % exists while `deploy/flags/availability-record.yaml` is missing or not signed (`signed: true`, `signed_by`, `signed_at`). The location and format of that record are an assumption that the platform may change. The tests are `tests/CLI/bats/flags_lint.bats`.

`routes-drift` regenerates the route file of the API gateway with `service routes-export` (standard output) and diffs it against `deploy/routes/user-service.json`. The file is derived from the OpenAPI document of the router, so a route that is added, removed or changes its authentication or body limit makes the target fail until the file is regenerated with `cargo run --locked -p service -- routes-export --output deploy/routes/user-service.json`. `/metrics` and `/healthz` are never listed, and the placeholder `UPSTREAM` stays in every route until the file is sent to the gateway.
