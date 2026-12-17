# Make targets of this service

The targets of `make/service.mk`: what this service adds to the template. Class, needs and the CI column mean what they mean in [`make-targets.md`](make-targets.md).

| Target | Class | Needs | In `make ci` | What it does |
| --- | --- | --- | --- | --- |
| `integration-tests-pooler` | TOOL + HOST | database, test database, `pooler` | no | Run the integration tests through PgBouncer in transaction mode |
| `migration-lint` | HOST | none | no | Fail when a migration drops, renames, narrows a type or adds NOT NULL without a default |
| `pooler-safety` | HOST | none | no | Fail when SQL in the sources or migrations needs session state behind a transaction pooler |

`pooler-safety` and `migration-lint` run `scripts/service/pooler-safety.py` and `scripts/service/migration-lint.py`, which take optional paths and print `file:line: reason` for every violation (exit status 1; 2 for an unknown path).
