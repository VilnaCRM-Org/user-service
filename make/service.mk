# Targets of this service that the template does not have. Documented in docs/make-targets-service.md.

.PHONY: pooler-safety migration-lint integration-tests-pooler no-emf no-legacy secret-isolation service-checks flags-lint image-runtime-test helm-test observability-lint check-gate-lanes routes-drift

pooler-safety: ## Fail when SQL in the sources or migrations needs session state behind a transaction pooler
	python3 scripts/service/pooler-safety.py

migration-lint: ## Fail when a migration drops, renames, narrows a type or adds NOT NULL without a default
	python3 scripts/service/migration-lint.py

flags-lint: ## Fail when a flag file has no default-off, a flag in use is removed or a step above 5 percent has no signed record
	sh scripts/service/flags-lint.sh

image-runtime-test: ## Prove the hardening of the production image: uid 10001, read-only root, no shell, no setuid, ports 8080 and 9090
	$(REQUIRE_DOCKER)
	$(if $(IMAGE_TO_TEST),,$(MAKE) --no-print-directory build-prod-image)
	scripts/service/image-runtime-test.sh "$(or $(IMAGE_TO_TEST),$(APP_IMAGE))"

helm-test: ## Lint, unit-test (helm-unittest) and schema-check (kubeconform) the Helm chart for its three values files
	$(REQUIRE_DOCKER)
	scripts/service/helm-test.sh "$(HELM_CHART_DIR)"

observability-lint: ## Check the alerts (promtool check and test), runbooks, metric names and dashboards of the observability pack
	$(REQUIRE_DOCKER)
	scripts/service/observability-lint.sh "$(HELM_CHART_DIR)"

check-gate-lanes: ## Fail when a lane of the post-deploy gate is removed, undeclared, switched off in TEST or its copy of the smoke scripts is stale
	python3 scripts/service/check-gate-lanes.py

ROUTES_FILE := deploy/routes/user-service.json
ROUTES_EXPORT_CMD = cargo run --locked --quiet -p service -- routes-export

routes-drift: ## Fail when deploy/routes/user-service.json differs from the routes that the router serves
	@$(EXEC) $(ROUTES_EXPORT_CMD) | diff -u $(ROUTES_FILE) - || { echo 'routes-drift: $(ROUTES_FILE) is stale; regenerate it with: $(ROUTES_EXPORT_CMD) --output $(ROUTES_FILE)' >&2; exit 1; }

integration-tests-pooler: ensure-deps setup-test-db ## Run the integration tests through PgBouncer in transaction mode
	$(DOCKER_COMPOSE) --profile pooler up --detach --wait --no-recreate pooler
	$(EXEC) $(TEST_ENV) sh -c 'DATABASE_URL="postgres://$$DB_TEST_USER:$$DB_TEST_PASSWORD@$$DB_HOST:$$POOLER_PORT/$${DB_NAME}_test" exec $(INTEGRATION_CMD)'

HELM_CHART_DIR ?= deploy/helm/user-service

NO_EMF_PATTERN := cloudwatch|\bemf\b|embedded[ -]metric[ -]format|"_aws"|aws_emf


no-emf: ## Fail on an EMF or CloudWatch string anywhere in the repository (legacy PHP and planning excluded)
	@if git grep --untracked -n -I -i -E '$(NO_EMF_PATTERN)' -- . ':(exclude)legacy' ':(exclude)specs' ':(exclude)_bmad' ':(exclude)bmalph' ':(exclude)make/service.mk' ':(exclude)tests/CLI/bats/no_emf.bats' ':(exclude)CHANGELOG.md' ':(exclude)*.dat' ':(exclude)docs/make-targets.md' ':(exclude)docs/make-targets-service.md'; then \
		echo 'no-emf: the lines above name EMF or CloudWatch; metrics are exposed as Prometheus text (FR-18)' >&2; \
		exit 1; \
	fi

# What the PHP service ran on and the Rust service does not: MongoDB, the AWS SDK and CLI, LocalStack, SQS, the SES
# API, EMF and ECR. `aws-lc-rs`, the TLS crate, is no AWS service and does not match.
NO_LEGACY_PATTERN := mongo|\baws-(config|sdk|smithy|load-tests|cli)|aws_cli|\bAWS_(SQS|SES|CLI)|localstack|\bsqs\b|\bses(v2)?\b|amazonses|\becr\b|$(NO_EMF_PATTERN)
# Story 16.6 deletes legacy/php and empties this list. `legacy` and the planning folders describe the PHP service,
# `features` and `CHANGELOG.md` carry its history, the Bats suites test the removed AWS targets, and the other files
# are the leftovers of the AWS stack and prose that names it, which 16.6 removes (the protected ones under the label
# approved-config-change).
NO_LEGACY_EXCEPTIONS := crates/identity/user/infrastructure/data/public_suffix_list.dat legacy specs _bmad bmalph features CHANGELOG.md make/service.mk tests/CLI/bats \
	.claude/settings.json architecture.toml make/tool-versions.mk xtask/src/arch/config/tests.rs \
	crates/identity/user/domain/src/passkey/ports.rs crates/identity/user/infrastructure/src/persistence/reaper.rs \
	migrations/20271001000000_create_passkeys.up.sql docs/adr/0008-tests-coverage-mutation.md \
	docs/adr/0012-container-images.md docs/environment.md docs/extension-seams.md docs/load-testing.md \
	docs/make-targets-service.md docs/make-targets.md docs/operations.md
NO_LEGACY_PHP_FILES := '*.php' 'composer.json' 'composer.lock' 'symfony.lock' 'phpunit.xml*' 'phpstan*.neon' 'deptrac.yaml'

no-legacy: ## Fail on a PHP file or a MongoDB, AWS, LocalStack, SQS, SES, EMF or ECR reference outside the exception list
	@fail=0; \
	php="$$(git ls-files --cached --others --exclude-standard -- $(NO_LEGACY_PHP_FILES) | grep -v '^legacy/' || true)"; \
	if [ -n "$$php" ]; then printf '%s\n' "$$php"; echo 'no-legacy: the files above are PHP files outside legacy/' >&2; fail=1; fi; \
	if git grep --untracked -n -I -i -E '$(NO_LEGACY_PATTERN)' -- . $(foreach p,$(NO_LEGACY_EXCEPTIONS),':(exclude)$(p)'); then \
		echo 'no-legacy: the lines above name MongoDB, AWS, LocalStack, SQS, SES, EMF or ECR; the service runs on PostgreSQL, Kafka, Valkey and Kubernetes' >&2; fail=1; \
	fi; \
	exit $$fail

secret-isolation: ## Fail when a pull-request job has a write token, a secret or persisted credentials, or a secret job has no Environment
	python3 scripts/service/secret-isolation.py

# The gate of the service workflow (story 16.4). helm-test and observability-lint need Docker, routes-drift builds
# the service. The cheap greps run first.
SERVICE_CHECKS := pooler-safety migration-lint no-emf no-legacy secret-isolation flags-lint check-gate-lanes helm-test observability-lint routes-drift

service-checks: ## Run the checks of this service: pooler safety, migration lint, no-EMF, no-legacy, secret isolation, flags, gate lanes, chart tests, promtool, route drift
	@for target in $(SERVICE_CHECKS); do \
		echo "== make $$target"; \
		$(MAKE) --no-print-directory $$target || exit $$?; \
	done
