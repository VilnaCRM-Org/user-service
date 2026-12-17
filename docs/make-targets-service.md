# Make targets of this service

The targets of `make/service.mk`: what this service adds to the template. Class, needs and the CI column mean what they mean in [`make-targets.md`](make-targets.md).

| Target | Class | Needs | In `make ci` | What it does |
| --- | --- | --- | --- | --- |
| `flags-lint` | HOST | none | no | Fail when a flag file has no default-off, a flag in use is removed or a step above 5 percent has no signed record |
| `helm-test` | HOST | Docker and network access (kubeconform downloads the schemas) | no | Lint, unit-test (helm-unittest) and schema-check (kubeconform) the Helm chart for its three values files |
| `image-runtime-test` | HOST | production image (built when `IMAGE_TO_TEST` is empty) | no | Prove the hardening of the production image: uid 10001, read-only root, no shell, no setuid, ports 8080 and 9090 |
| `integration-tests-pooler` | TOOL + HOST | database, test database, `pooler` | no | Run the integration tests through PgBouncer in transaction mode |
| `migration-lint` | HOST | none | no | Fail when a migration drops, renames, narrows a type or adds NOT NULL without a default |
| `pooler-safety` | HOST | none | no | Fail when SQL in the sources or migrations needs session state behind a transaction pooler |

`pooler-safety` and `migration-lint` run `scripts/service/pooler-safety.py` and `scripts/service/migration-lint.py`, which take optional paths and print `file:line: reason` for every violation (exit status 1; 2 for an unknown path).

`image-runtime-test` runs `scripts/service/image-runtime-test.sh` on `IMAGE_TO_TEST` or the image `build-prod-image` builds (`APP_IMAGE`). It reads the image configuration, exports the file system and fails on a shell, package manager, git, `.env*` file, `*.pem` file, setuid or setgid bit or file capability, then starts containers with `--read-only` to prove that a file at the root cannot be written as uid 10001 while the in-memory temp directory can, and that `healthcheck` (web) and `healthcheck --worker` (a heartbeat file that is fresh, stale or missing) report as designed. The image-level web and worker health against compose and `make image-scan` run in CI.

`helm-test` runs `scripts/service/helm-test.sh` on `HELM_CHART_DIR` (default `deploy/helm/user-service`) with the images `HELM_UNITTEST_IMAGE` (which ships Helm) and `KUBECONFORM_IMAGE`, pinned by tag and digest in the script. It runs `helm lint --strict` and `helm template` with `values-local.yaml`, `values-test.yaml` and `values-prod.yaml`, checks that a render without values or without `frontendBaseUrl` fails, runs `helm unittest --strict` over `tests/` (a test fails on any `StatefulSet`, PersistentVolumeClaim or CloudNativePG `Cluster`), validates every rendered manifest with kubeconform against the schemas of Kubernetes `KUBERNETES_SCHEMA_VERSION`, and proves that every variable of `docs/environment.md` can be set: through `config`, or, for the few the chart sets itself and the credentials, through its typed values and the `secret.existingSecret` Secret. The templates end in `.yaml.txt` because Go-template text is no YAML for yamllint and prettier; the unit tests run on a copy that drops the `.txt`.

`flags-lint` runs `scripts/service/flags-lint.sh` (which calls `flags-lint.py`) on `deploy/flags/{test,prod}.yaml`, GO Feature Flag files that define `user-service.k8s-exposure`: off by default, with the QA cohort as a targeting rule and the ladder QA cohort, 1, 5, 25, 50 and 100 % in `metadata.exposureLadder`. It fails when a flag has no default-off rule, when the exposure flag or its ladder is missing, when a flag that the Rust sources read (`Flag::off("...")`) is defined in no deploy file, and when a rollout step above 5 % exists while `deploy/flags/availability-record.yaml` is missing or not signed (`signed: true`, `signed_by`, `signed_at`). The location and format of that record are an assumption that the platform may change. The tests are `tests/CLI/bats/flags_lint.bats`.
