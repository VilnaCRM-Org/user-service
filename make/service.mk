# Targets of this service that the template does not have. Documented in docs/make-targets-service.md.

.PHONY: pooler-safety migration-lint integration-tests-pooler no-emf no-legacy no-legacy-selftest secret-isolation service-checks flags-lint image-runtime-test helm-test observability-lint check-gate-lanes routes-drift dlq-retention dlq-retention-selftest release-ci-check-selftest image-findings-issue-selftest test-modules toolchain-copies ensure-secured-valkey schema-compat schema-compat-selftest test-deployed-smoke test-deployed-smoke-prod-safe test-deployed-schemathesis test-deployed-schemathesis-prod-safe soak-check-selftest platform-activation

pooler-safety: ## Fail when SQL in the sources or migrations needs session state behind a transaction pooler, then self-test the exception
	python3 scripts/service/pooler-safety.py
	python3 scripts/service/test_pooler_safety.py

migration-lint: ## Fail when a migration drops, renames, narrows a type, adds NOT NULL without a default or builds a plain index on an existing table, then self-test the linter
	python3 scripts/service/migration-lint.py
	python3 scripts/service/test_migration_lint.py

flags-lint: ## Fail when a flag file has no default-off, a flag in use is removed or a step above 5 percent has no signed record, then self-test the linter
	sh scripts/service/flags-lint.sh
	python3 scripts/service/flags-lint-selftest.py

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
	python3 scripts/service/test_check_gate_lanes.py

dlq-retention: ## Fail when a dead-letter topic of deploy/kafka/topics.yaml keeps its messages less than 14 days (NFR-20)
	python3 scripts/service/dlq-retention.py

dlq-retention-selftest: ## Prove that dlq-retention fails on a dead-letter topic below 14 days, without a retention, with a text, without a dead-letter topic and on a creation script override
	python3 scripts/service/test_dlq_retention.py

test-modules: ## Fail when a src/**/tests.rs is declared by no module, so its tests never run, then self-test the check
	python3 scripts/service/check-test-modules.py
	python3 scripts/service/test_check_test_modules.py

toolchain-copies: ## Fail when .qlty/qlty.toml names another Rust than rust-toolchain.toml, then self-test the check
	python3 scripts/service/check-toolchain-copies.py
	python3 scripts/service/test_check_toolchain_copies.py

release-ci-check-selftest: ## Prove that the publish precondition of release-image.yml fails closed and requires the checks of docs/repository-settings.md
	python3 scripts/service/test_release_ci_check.py

platform-activation: ## Fail when a prepared file of deploy/platform-activation no longer fits the repository, then self-test the check
	python3 scripts/service/platform-activation.py
	python3 scripts/service/test_platform_activation.py

soak-check-selftest: ## Prove that the memory gate of publish.yml fails without a recent green soak of every scenario
	python3 scripts/service/test_soak_check.py
	python3 scripts/service/test_memory_budgets.py

image-findings-issue-selftest: ## Prove that the writer of the image-scan issue opens one issue, updates it instead of a second one and changes nothing without findings
	python3 scripts/service/test_image_findings_issue.py

# The secured Valkey servers that the integration tests connect to. Every target that runs those tests starts them.
ensure-secured-valkey: ## Start the Valkey with ACL users and the TLS-only Valkey of the integration tests unless this shell is the development container
	@[ "$(IN_DEV_CONTAINER)" = 1 ] || $(MAKE) --no-print-directory start-deps DEPS='valkey-acl valkey-certs valkey-tls'

# Kept here and not in the Makefile, which the template sync overwrites.
SECURED_VALKEY_TARGETS := integration-tests integration-tests-pooler all-tests tests-with-coverage coverage-xml coverage-html \
	mutation-tests mutation-tests-diff schema-compat
$(SECURED_VALKEY_TARGETS): ensure-secured-valkey

ROUTES_FILE := deploy/routes/user-service.json
ROUTES_EXPORT_CMD = cargo run --locked --quiet -p service -- routes-export

routes-drift: ## Fail when deploy/routes/user-service.json differs from the routes that the router serves
	@$(EXEC) $(ROUTES_EXPORT_CMD) | diff -u $(ROUTES_FILE) - || { echo 'routes-drift: $(ROUTES_FILE) is stale; regenerate it with: $(ROUTES_EXPORT_CMD) --output $(ROUTES_FILE)' >&2; exit 1; }

schema-compat: ensure-deps setup-test-db ## Prove schema N works with code N-1: run the integration tests of the merge base against the migrations of this tree (FR-9)
	SCHEMA_COMPAT_TEST_CMD='$(INTEGRATION_CMD)' scripts/ci/schema-compat.sh $(base_ref)

schema-compat-selftest: ## Prove in scratch repositories that schema-compat skips an unchanged migrations directory, runs the old tests on the new one and fails when they fail
	bash scripts/ci/test_schema_compat.sh

integration-tests-pooler: ensure-deps setup-test-db ## Run the integration tests through PgBouncer in transaction mode, then prove that the login opens no other database through it
	$(DOCKER_COMPOSE) --profile pooler up --detach --wait --no-recreate pooler
	$(EXEC) $(TEST_ENV) sh -c 'DATABASE_URL="postgres://$$DB_TEST_USER:$$DB_TEST_PASSWORD@$$DB_HOST:$$POOLER_PORT/$${DB_NAME}_test" exec $(INTEGRATION_CMD)'
	scripts/compose/check-isolation.sh --pooler

# The suites of the deployed site (S14.14). The reusable workflow deployed-verify.yml of bootstrap-infrastructure runs each
# target as a job of its own with SITE_URL, and in production the target with the end `-prod-safe`, which only reads.
# ALLOW_HTTP=1 admits a plain address, for a local service.
SITE_URL ?=
ALLOW_HTTP ?=
REQUIRE_SITE_URL = @case '$(SITE_URL)' in https://*) ;; http://*) [ '$(ALLOW_HTTP)' = 1 ] || { echo 'SITE_URL must be an https address' >&2; exit 2; } ;; *) echo 'SITE_URL is required, for example https://api.vilnacrmtest.com' >&2; exit 2 ;; esac
DEPLOYED_K6 = docker run --rm --network host -v '$(CURDIR)/tests/deployed-smoke:/scripts:ro' -e BASE_URL='$(SITE_URL)' -e ALLOW_HTTP='$(ALLOW_HTTP)'
# The operations and checks of the gate Job (gate.lanes.schemathesis of the chart), slower than the limit of 100 anonymous
# requests a minute.
DEPLOYED_SCHEMATHESIS = docker run --rm --network host -v '$(CURDIR)/.github/openapi-spec:/data:ro' $(SCHEMATHESIS_IMAGE) run /data/spec.yaml --url '$(SITE_URL)' --include-method=GET --max-examples=20 --checks=not_a_server_error,status_code_conformance --rate-limit=80/m

test-deployed-smoke: ## Smoke the deployed site at SITE_URL from outside: readiness, sign-in and token endpoints, p95 and error budget
	$(REQUIRE_SITE_URL)
	$(DEPLOYED_K6) $(K6_IMAGE) run /scripts/public.js

test-deployed-smoke-prod-safe: ## The GET requests of test-deployed-smoke only
	$(REQUIRE_SITE_URL)
	$(DEPLOYED_K6) -e READ_ONLY=1 $(K6_IMAGE) run /scripts/public.js

test-deployed-schemathesis: ## Test the GET operations of the deployed site at SITE_URL against the OpenAPI snapshot
	$(REQUIRE_SITE_URL)
	$(DEPLOYED_SCHEMATHESIS)

test-deployed-schemathesis-prod-safe: ## The same without the operations that start a social sign-in or an OAuth authorization
	$(REQUIRE_SITE_URL)
	$(DEPLOYED_SCHEMATHESIS) --exclude-path-regex='^/api/(auth/social|oauth/authorize)'

HELM_CHART_DIR ?= deploy/chart

NO_EMF_PATTERN := cloudwatch|\bemf\b|embedded[ -]metric[ -]format|"_aws"|aws_emf


no-emf: ## Fail on an EMF or CloudWatch string anywhere in the repository (the planning folders excluded)
	@if git grep --untracked -n -I -i -E '$(NO_EMF_PATTERN)' -- . ':(exclude)specs' ':(exclude)_bmad' ':(exclude)bmalph' ':(exclude)make/service.mk' ':(exclude)CHANGELOG.md' ':(exclude)*.dat' ':(exclude)docs/make-targets.md' ':(exclude)docs/make-targets-service.md'; then \
		echo 'no-emf: the lines above name EMF or CloudWatch; metrics are exposed as Prometheus text (FR-18)' >&2; \
		exit 1; \
	fi

# What the PHP service ran on and the Rust service does not: MongoDB, the AWS SDK and CLI, LocalStack, SQS, the SES
# API, EMF and ECR. `aws-lc-rs`, the TLS crate, is no AWS service and does not match.
NO_LEGACY_PATTERN := mongo|\baws-(config|sdk|smithy|load-tests|cli)|aws_cli|\bAWS_(SQS|SES|CLI)|localstack|\bsqs\b|\bses(v2)?\b|amazonses|\becr\b|$(NO_EMF_PATTERN)
# The exception list of the leftovers is empty. What stays out of the scan is not a leftover:
# the public suffix list (third-party data), the planning folders, the changelog, this file and the two make-target
# pages (they name the target no-emf) and the fixture of the
# architecture gate that tests the glob `aws-*` (protected, see xtask/src/arch/config/tests.rs) and the passkeys
# migration, whose comment names the old TTL index (an applied migration is immutable: its checksum must not change),
# and deny.toml, whose ban list names the AWS SDK crates to keep them out.
NO_LEGACY_OUT_OF_SCOPE := crates/identity/user/infrastructure/data/public_suffix_list.dat specs _bmad bmalph CHANGELOG.md make/service.mk xtask/src/arch/config/tests.rs migrations/20271001000000_create_passkeys.up.sql docs/make-targets.md docs/make-targets-service.md deny.toml
NO_LEGACY_PHP_FILES := '*.php' 'composer.json' 'composer.lock' 'symfony.lock' 'phpunit.xml*' 'phpstan*.neon' 'deptrac.yaml'

no-legacy: ## Fail on a PHP file or a MongoDB, AWS, LocalStack, SQS, SES, EMF or ECR reference; no exception list
	@fail=0; \
	php="$$(git ls-files --cached --others --exclude-standard -- $(NO_LEGACY_PHP_FILES) || true)"; \
	if [ -n "$$php" ]; then printf '%s\n' "$$php"; echo 'no-legacy: the files above are PHP files' >&2; fail=1; fi; \
	if git grep --untracked -n -I -i -E '$(NO_LEGACY_PATTERN)' -- . $(foreach p,$(NO_LEGACY_OUT_OF_SCOPE),':(exclude)$(p)'); then \
		echo 'no-legacy: the lines above name MongoDB, AWS, LocalStack, SQS, SES, EMF or ECR; the service runs on PostgreSQL, Kafka, Valkey and Kubernetes' >&2; fail=1; \
	fi; \
	exit $$fail

# Negative test of no-legacy: in a scratch git repository a clean tree must pass, then an untracked file with a word of
# each kind of legacy reference, and a PHP file, must each fail the same target. The scratch directory is removed on exit.
no-legacy-selftest: ## Prove that no-legacy fails on a planted legacy reference and on a PHP file
	@mk="$(abspath make/service.mk)"; scratch="$$(mktemp -d)"; trap 'rm -r "$$scratch"' EXIT; \
	cd "$$scratch" && git init -q . && printf 'PostgreSQL only\n' > clean.md && git add clean.md; \
	$(MAKE) --no-print-directory -f "$$mk" no-legacy >/dev/null 2>&1 || { echo 'no-legacy-selftest: no-legacy fails on a clean tree' >&2; exit 1; }; \
	for word in 'MongoDB' 'localstack' 'aws-sdk-sqs' 'AWS_SES_KEY' 'ecr' 'CloudWatch'; do \
		printf '%s\n' "$$word" > planted.md; \
		if $(MAKE) --no-print-directory -f "$$mk" no-legacy >/dev/null 2>&1; then echo "no-legacy-selftest: no-legacy passed on a planted '$$word'" >&2; exit 1; fi; \
	done; \
	: > planted.php; \
	if $(MAKE) --no-print-directory -f "$$mk" no-legacy >/dev/null 2>&1; then echo 'no-legacy-selftest: no-legacy passed on a PHP file' >&2; exit 1; fi; \
	echo 'no-legacy-selftest: no-legacy rejects every planted legacy reference'

secret-isolation: ## Fail when a pull-request job has a write token, a secret or persisted credentials, or a secret job has no Environment
	python3 scripts/service/secret-isolation.py

# The gate of the service workflow (story 16.4). helm-test and observability-lint need Docker, routes-drift builds
# the service. The cheap greps run first.
SERVICE_CHECKS := pooler-safety migration-lint test-modules toolchain-copies no-emf no-legacy no-legacy-selftest secret-isolation flags-lint check-gate-lanes dlq-retention dlq-retention-selftest schema-compat-selftest release-ci-check-selftest image-findings-issue-selftest soak-check-selftest platform-activation helm-test observability-lint routes-drift

service-checks: ## Run the checks of this service: pooler safety, migration lint, no-EMF, no-legacy, secret isolation, flags, gate lanes, chart tests, promtool, route drift
	@for target in $(SERVICE_CHECKS); do \
		echo "== make $$target"; \
		$(MAKE) --no-print-directory $$target || exit $$?; \
	done

# The library chart of the platform (deploy/chart/Chart.yaml). Every target that renders the chart needs it in
# charts/, which git ignores. No target of its own: the archive is a file that the targets below depend on.

HELM_LIBRARY_VERSION := $(shell sed -n '/^dependencies:/,/^[a-z]/s/^ *version: *//p' "$(HELM_CHART_DIR)/Chart.yaml" 2>/dev/null)
HELM_LIBRARY := $(HELM_CHART_DIR)/charts/vilna-service-$(HELM_LIBRARY_VERSION).tgz

$(HELM_LIBRARY): $(HELM_CHART_DIR)/vilna-service.digest $(HELM_CHART_DIR)/Chart.yaml
	scripts/service/chart-library.sh "$(HELM_CHART_DIR)"

helm-test observability-lint: $(HELM_LIBRARY)
