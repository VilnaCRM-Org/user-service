# Load environment variables from .env.test
include .env.test
export OAUTH_ENCRYPTION_KEY
export TWO_FACTOR_ENCRYPTION_KEY

# Parameters
PROJECT       = user-service
GIT_AUTHOR    = Kravalg
LOAD_TEST_CONFIG = tests/Load/config.prod.json
LOAD_TEST_COMPOSE_PROJECT ?= $(PROJECT)-load-tests
LOAD_TEST_API_HOST ?= localhost
LOAD_TEST_API_PORT ?= 18081
LOAD_TEST_MAILCATCHER_SMTP_PORT ?= 1125
LOAD_TEST_MAILCATCHER_HTTP_PORT ?= 1180
LOAD_TEST_DELAY_BETWEEN_SCENARIOS ?= 0
LOAD_TEST_RECOVERY_AFTER_SCENARIOS ?= cachePerformance
LOAD_TEST_RECOVERY_SETTLE_SECONDS ?= 5
LOAD_TEST_RESET_BEFORE_SCENARIOS ?= graphQLGetUsers
MEMORY_SOAK_ROUNDS ?= 6
MEMORY_SOAK_WARMUP_ROUNDS ?= 2
MEMORY_SOAK_SETTLE_SECONDS ?= 5
WORKER_MEMORY_STEP_TOLERANCE_KB ?= 2048
WORKER_MEMORY_TOTAL_GROWTH_TOLERANCE_KB ?= 12288
MEMORY_SOAK_SCENARIOS ?=

# Executables: local only
SYMFONY_BIN   = symfony
DOCKER        = docker
DOCKER_COMPOSE = docker compose
DOCKER_COMPOSE_LOAD_TEST = LOAD_TEST_API_PORT=$(LOAD_TEST_API_PORT) LOAD_TEST_MAILCATCHER_SMTP_PORT=$(LOAD_TEST_MAILCATCHER_SMTP_PORT) LOAD_TEST_MAILCATCHER_HTTP_PORT=$(LOAD_TEST_MAILCATCHER_HTTP_PORT) $(DOCKER_COMPOSE) -p $(LOAD_TEST_COMPOSE_PROJECT) -f docker-compose.load-tests.yml
LOAD_TEST_RUNTIME_RECOVERY_ENV = LOAD_TEST_DELAY_BETWEEN_SCENARIOS="$(LOAD_TEST_DELAY_BETWEEN_SCENARIOS)" LOAD_TEST_RECOVERY_AFTER_SCENARIOS="$(LOAD_TEST_RECOVERY_AFTER_SCENARIOS)" LOAD_TEST_RECOVERY_SETTLE_SECONDS="$(LOAD_TEST_RECOVERY_SETTLE_SECONDS)" LOAD_TEST_RESET_BEFORE_SCENARIOS="$(LOAD_TEST_RESET_BEFORE_SCENARIOS)" LOAD_TEST_COMPOSE_PROJECT="$(LOAD_TEST_COMPOSE_PROJECT)" LOAD_TEST_CONFIG_FILE="$(LOAD_TEST_CONFIG)" LOAD_TEST_API_HOST="$(LOAD_TEST_API_HOST)" LOAD_TEST_API_PORT="$(LOAD_TEST_API_PORT)"
DOCKER_COMPOSE_SCHEMATHESIS = $(DOCKER_COMPOSE) -f docker-compose.yml -f docker-compose.schemathesis.yml
# Pinned Schemathesis image to avoid CI drift
SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5
SCHEMATHESIS_API_PORT ?= 8081
SCHEMATHESIS_BASE_URL ?= http://localhost:$(SCHEMATHESIS_API_PORT)
SCHEMATHESIS_CLIENT_ID ?= dc0bc6323f16fecd4224a3860ca894c5
SCHEMATHESIS_CLIENT_SECRET ?= 8897b24436ac63e457fbd7d0bd5b678686c0cb214ef92fa9e8464fc7
SCHEMATHESIS_AUTH = $(SCHEMATHESIS_CLIENT_ID):$(SCHEMATHESIS_CLIENT_SECRET)

# Executables
EXEC_PHP      = $(DOCKER_COMPOSE) exec php
EXEC_PHP_SCHEMATHESIS = $(DOCKER_COMPOSE_SCHEMATHESIS) exec php
COMPOSER      = $(EXEC_PHP) composer
GIT           = git
EXEC_PHP_TEST_ENV = $(DOCKER_COMPOSE) exec -T -e APP_ENV=test php
EXEC_PHP_TEST_ENV_NOTTY = $(DOCKER_COMPOSE) exec -T -e APP_ENV=test php
EXEC_PHP_TEST_ENV_NODEBUG = $(DOCKER_COMPOSE) exec -T -e APP_ENV=test -e APP_DEBUG=0 php
EXEC_PHP_PROD_ENV_NODEBUG = $(DOCKER_COMPOSE) exec -T -e APP_ENV=prod -e APP_DEBUG=0 php
PASSKEY_CI_PRODUCTION_ENV = -e APP_ENV=prod -e APP_DEBUG=0 -e PASSKEY_RP_ID=example.com -e PASSKEY_RP_NAME=VilnaCRM -e PASSKEY_ALLOWED_ORIGINS=https://example.com -e PASSKEY_TIMEOUT_SECONDS=300 -e PASSKEY_CHALLENGE_TTL_SECONDS=300 -e PASSKEY_PRODUCTION_TRAFFIC_ENABLED=false -e PASSKEY_PRODUCTION_MONITORING_READY=false -e OAUTH_ENCRYPTION_KEY_TYPE=plain -e APP_SECRET=$(PASSKEY_CI_APP_SECRET) -e MONGODB_URL=mongodb://$(PASSKEY_CI_DB_USER):$(PASSKEY_CI_DB_PASSWORD)@database:27017
# CI-only production-mode credentials: prod refuses the committed APP_SECRET and DB password.
# Random per make invocation (':=' evaluates them once), never committed, so copying this target
# into a deployment cannot yield a secret that passes the boot guard.
PASSKEY_CI_APP_SECRET := $(shell head -c 16 /dev/urandom | od -An -tx1 | tr -d ' \n')
PASSKEY_CI_DB_USER = passkey_ci
PASSKEY_CI_DB_PASSWORD := $(shell head -c 16 /dev/urandom | od -An -tx1 | tr -d ' \n')
PASSKEY_CI_DB_USER_SCRIPT = const admin = db.getSiblingDB("admin"); const user = {pwd: "$(PASSKEY_CI_DB_PASSWORD)", roles: ["readWriteAnyDatabase", "dbAdminAnyDatabase"]}; if (admin.getUser("$(PASSKEY_CI_DB_USER)") === null) { admin.createUser(Object.assign({user: "$(PASSKEY_CI_DB_USER)"}, user)); } else { admin.updateUser("$(PASSKEY_CI_DB_USER)", user); }
EXEC_PHP_LOAD_TEST_ENV = $(DOCKER_COMPOSE_LOAD_TEST) exec -e APP_ENV=load_test php
EXEC_PHP_LOAD_TEST_ENV_NODEBUG = $(DOCKER_COMPOSE_LOAD_TEST) exec -e APP_ENV=load_test -e APP_DEBUG=0 php

# Alias
SYMFONY       = $(EXEC_PHP) bin/console
SYMFONY_TEST_ENV = $(EXEC_PHP_TEST_ENV) bin/console
SYMFONY_TEST_ENV_NODEBUG = $(EXEC_PHP_TEST_ENV_NODEBUG) bin/console
SYMFONY_PROD_ENV_NODEBUG = $(EXEC_PHP_PROD_ENV_NODEBUG) bin/console
SYMFONY_LOAD_TEST_ENV = $(EXEC_PHP_LOAD_TEST_ENV) bin/console
SYMFONY_LOAD_TEST_ENV_NODEBUG = $(EXEC_PHP_LOAD_TEST_ENV_NODEBUG) bin/console

# Executables: vendors
BEHAT         = php -d memory_limit=-1 ./vendor/bin/behat --stop-on-failure -n features
BEHAT_ENV     = env APP_ENV=test APP_DEBUG=0
PHPUNIT       = ./vendor/bin/phpunit
PSALM         = ./vendor/bin/psalm
PHP_CS_FIXER  = ./vendor/bin/php-cs-fixer
DEPTRAC       = ./vendor/bin/deptrac
INFECTION     = ./vendor/bin/infection
INFECTION_THREADS ?= 4
INFECTION_COVERAGE_DIR = /tmp/infection

# Misc
.DEFAULT_GOAL = help
.RECIPEPREFIX +=
.PHONY: \
	ai-review-loop \
	all \
	all-tests \
	average-load-tests \
	bats \
	behat \
	bmad-fr-nfr-review-gate \
	bmalph-claude \
	bmalph-codex \
	bmalph-init \
	bmalph-install \
	bmalph-setup \
	build \
	build-k6-docker \
	build-spectral-docker \
	cache-clear \
	cache-performance-load-tests \
	cache-performance-tests \
	cache-warmup \
	check-jwt-key-permissions \
	check-requirements \
	check-security \
	check-workflow-secret-isolation \
	ci \
	ci-deptrac \
	ci-mutation \
	ci-preflight \
	ci-sequential \
	ci-static-analysis \
	ci-tests-and-openapi \
	clean \
	clear-test-expression-language-caches \
	commands \
	composer-validate \
	coverage-html \
	coverage-xml \
	create-oauth-client \
	deptrac \
	deptrac-debug \
	doctrine-migrations-generate \
	doctrine-migrations-migrate \
	down \
	execute-load-tests-script \
	generate-graphql-spec \
	generate-openapi-spec \
	help \
	infection \
	install \
	integration-tests \
	load-fixtures \
	load-tests \
	logs \
	memory-load-soak-tests \
	memory-load-soak-tests-full \
	memory-tests \
	new-logs \
	openapi-diff \
	passkey-ci-production-readiness \
	passkey-production-readiness \
	passkey-test-readiness \
	phpcsfixer \
	phpinsights \
	phpmd \
	pr-comments \
	pr-comments-all \
	pr-comments-current \
	pr-comments-to-file \
	ps \
	psalm \
	psalm-security \
	psalm-security-report \
	purge \
	reset-db \
	schemathesis-validate \
	setup-load-test-db \
	setup-test-db \
	sh \
	smoke-load-tests \
	spike-load-tests \
	start \
	start-memory-tests \
	start-prod-loadtest \
	stop \
	stop-prod-loadtest \
	stress-load-tests \
	test \
	test-poc-publisher \
	tests-with-coverage \
	unit-tests \
	up \
	update \
	update-public-suffix-list \
	validate-configuration \
	validate-openapi-spec

all: ci
clean: purge
test: all-tests

# Conditional execution based on CI environment variable
EXEC_ENV ?= $(EXEC_PHP_TEST_ENV)
ifeq ($(CI),1)
  EXEC_ENV =
endif

# Variables for environment and commands
FIXER_ENV = PHP_CS_FIXER_IGNORE_ENV=1
PHP_CS_FIXER_CMD = php ./vendor/bin/php-cs-fixer fix $(git ls-files -om --exclude-standard) --allow-risky=yes --config .php-cs-fixer.dist.php
COVERAGE_CMD = php -d memory_limit=-1 ./vendor/bin/phpunit --coverage-text
MEMORY_COVERAGE_CMD = php -d memory_limit=-1 ./vendor/bin/phpunit --configuration=phpunit.memory.xml.dist --coverage-text

GITHUB_HOST ?= github.com
FORMAT ?= markdown
BMALPH_PLATFORM ?= codex
BMALPH_DRY_RUN ?= false

define DOCKER_EXEC_WITH_ENV
$(DOCKER_COMPOSE) exec -e $(1) php $(2)
endef

# Conditional execution based on CI environment variable
ifeq ($(CI),1)
    RUN_PHP_CS_FIXER = $(FIXER_ENV) $(PHP_CS_FIXER_CMD)
    RUN_TESTS_COVERAGE = XDEBUG_MODE=coverage $(COVERAGE_CMD)
else
    RUN_PHP_CS_FIXER = $(call DOCKER_EXEC_WITH_ENV,$(FIXER_ENV),$(PHP_CS_FIXER_CMD))
    RUN_TESTS_COVERAGE = $(call DOCKER_EXEC_WITH_ENV,APP_ENV=test -e XDEBUG_MODE=coverage,$(COVERAGE_CMD))
endif
RUN_MEMORY_TESTS_COVERAGE = $(call DOCKER_EXEC_WITH_ENV,APP_ENV=test -e XDEBUG_MODE=coverage,$(MEMORY_COVERAGE_CMD))


#Input
CLIENT_NAME ?= default_value

export SYMFONY

help:
	@printf "\033[33mUsage:\033[0m\n  make [target] [arg=\"val\"...]\n\n\033[33mTargets:\033[0m\n"
	@grep -h -E '^[-a-zA-Z0-9_\.\/]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[32m%-15s\033[0m %s\n", $$1, $$2}'


bmalph-install: ## Install and verify BMALPH for BMALPH_PLATFORM=codex|claude-code
	bash scripts/local-coder/install-bmalph.sh --platform "$(BMALPH_PLATFORM)"

bmalph-codex: ## Install and verify BMALPH for Codex
	@$(MAKE) bmalph-install BMALPH_PLATFORM=codex

bmalph-claude: ## Install and verify BMALPH for Claude Code
	@$(MAKE) bmalph-install BMALPH_PLATFORM=claude-code

bmalph-init: ## Initialize BMALPH for current project; set BMALPH_DRY_RUN=true to preview safely
	bash scripts/local-coder/install-bmalph.sh --platform "$(BMALPH_PLATFORM)" --init $(if $(filter true TRUE 1 yes YES,$(BMALPH_DRY_RUN)),--dry-run,)

bmalph-setup: ## Install and initialize BMALPH for current project; defaults to BMALPH_PLATFORM=codex
	@$(MAKE) bmalph-init BMALPH_PLATFORM="$(BMALPH_PLATFORM)" BMALPH_DRY_RUN="$(BMALPH_DRY_RUN)"


ai-review-loop: ## Run local AI code review + fix loop (Codex default)
	./scripts/ai-review-loop.sh

bmad-fr-nfr-review-gate: ## Run BMAD spec-driven FR/NFR review gate; set BMAD_REVIEW_SPEC_PATH=specs/my-bundle
	@if [ -z "$${BMAD_REVIEW_SPEC_PATH:-}" ] && [ -z "$${AI_REVIEW_SPEC_PATH:-}" ]; then \
		echo "Error: BMAD_REVIEW_SPEC_PATH or AI_REVIEW_SPEC_PATH is required, for example specs/my-bundle"; \
		exit 1; \
	fi
	@./scripts/bmad-fr-nfr-review-gate.sh \
		--spec "$${BMAD_REVIEW_SPEC_PATH:-$${AI_REVIEW_SPEC_PATH}}" \
		$${BMAD_REVIEW_MANUAL_EVIDENCE:+--manual-evidence "$${BMAD_REVIEW_MANUAL_EVIDENCE}"} \
		$${BMAD_REVIEW_PR:+--pr "$${BMAD_REVIEW_PR}"} \
		$${BMAD_REVIEW_BASE:+--base "$${BMAD_REVIEW_BASE}"} \
		$${BMAD_REVIEW_MAX_ITER:+--max-iter "$${BMAD_REVIEW_MAX_ITER}"} \
		$${BMAD_REVIEW_VERIFY_CMD:+--verify-cmd "$${BMAD_REVIEW_VERIFY_CMD}"} \
		$${BMAD_REVIEW_LOG_DIR:+--log-dir "$${BMAD_REVIEW_LOG_DIR}"} \
		$${BMAD_REVIEW_IMPACT_CONTEXT:+--impact-context "$${BMAD_REVIEW_IMPACT_CONTEXT}"} \
		$${BMAD_REVIEW_AGENTS:+--agents "$${BMAD_REVIEW_AGENTS}"}

bats: ## Run tests for bash commands
	bats tests/CLI/bats/*_tests.bats

phpcsfixer: ## A tool to automatically fix PHP Coding Standards issues
	$(RUN_PHP_CS_FIXER)

composer-validate: ## The validate command validates a given composer.json and composer.lock
	$(COMPOSER) validate

check-requirements: ## Checks requirements for running Symfony and gives useful recommendations to optimize PHP for Symfony.
	$(EXEC_ENV) $(SYMFONY_BIN) check:requirements

check-security: ## Checks security issues in project dependencies. Without arguments, it looks for a "composer.lock" file in the current directory. Pass it explicitly to check a specific "composer.lock" file.
	$(EXEC_ENV) $(SYMFONY_BIN) security:check

check-jwt-key-permissions: ## Verify JWT key permissions are correct (AC: NFR-61, RC-03 fix)
	@echo "🔐 Checking JWT key permissions..."
	@PRIVATE_PERMS=$$(stat -c %a config/jwt/private.pem 2>/dev/null || stat -f %A config/jwt/private.pem 2>/dev/null || echo "ERROR"); \
	PUBLIC_PERMS=$$(stat -c %a config/jwt/public.pem 2>/dev/null || stat -f %A config/jwt/public.pem 2>/dev/null || echo "ERROR"); \
	if [ "$$PRIVATE_PERMS" != "600" ]; then \
		echo "❌ CRITICAL: private.pem has permissions $$PRIVATE_PERMS (expected 600)"; \
		echo "   Run: chmod 600 config/jwt/private.pem"; \
		exit 1; \
	fi; \
	if [ "$$PUBLIC_PERMS" != "644" ]; then \
		echo "❌ ERROR: public.pem has permissions $$PUBLIC_PERMS (expected 644)"; \
		echo "   Run: chmod 644 config/jwt/public.pem"; \
		exit 1; \
	fi; \
	echo "✅ JWT key permissions are correct (private: 600, public: 644)"

psalm: ## A static analysis tool for finding errors in PHP applications
	$(EXEC_ENV) $(PSALM)

psalm-security: ## Psalm security analysis
	$(EXEC_ENV) $(PSALM) --taint-analysis

psalm-security-report: ## Psalm security analysis with SARIF output
	$(EXEC_ENV) $(PSALM) --taint-analysis --report=results.sarif

phpmd: ## Instant PHP MD quality checks, static analysis, and complexity insights
	$(EXEC_ENV) ./vendor/bin/phpmd src ansi codesize,design,cleancode --exclude vendor
	$(EXEC_ENV) ./vendor/bin/phpmd tests ansi phpmd.tests.xml --exclude vendor,tests/CLI/bats/php

phpinsights: phpmd ## Instant PHP quality checks, static analysis, and complexity insights
	$(EXEC_ENV) ./vendor/bin/phpinsights --no-interaction --flush-cache --fix --ansi --disable-security-check
	$(EXEC_ENV) ./vendor/bin/phpinsights analyse tests --no-interaction --flush-cache --fix --disable-security-check --config-path=phpinsights-tests.php

unit-tests: ## Run unit tests
	@echo "Running unit tests with coverage requirement of 100%..."
	@$(RUN_TESTS_COVERAGE) --testsuite=Unit 2>&1 | tee /tmp/phpunit_output.txt
	@if grep -aEq "FAILURES!|ERRORS!" /tmp/phpunit_output.txt; then \
		echo "❌ TEST FAILURE: Some unit tests failed"; \
		exit 1; \
	fi
	@coverage=$$(sed 's/\x1b\[[0-9;]*m//g' /tmp/phpunit_output.txt | grep -a "^  Lines:" | awk '{print $$2}' | sed 's/%//' | head -1); \
	if [ -n "$$coverage" ]; then \
		if [ $$(echo "$$coverage < 100" | bc -l) -eq 1 ]; then \
			echo "❌ COVERAGE FAILURE: Line coverage is $$coverage%, but 100% is required. Please cover all lines of code and achieve the 100% code coverage"; \
			exit 1; \
		else \
			echo "✅ COVERAGE SUCCESS: Line coverage is $$coverage%"; \
		fi; \
	else \
		echo "❌ ERROR: Could not parse coverage from output"; \
		exit 1; \
	fi

deptrac: ## Check directory structure
	$(EXEC_ENV) $(DEPTRAC) analyse --config-file=deptrac.yaml --report-uncovered --fail-on-uncovered

deptrac-debug: ## Find files unassigned for Deptrac
	$(EXEC_ENV) $(DEPTRAC) debug:unassigned --config-file=deptrac.yaml

behat: setup-test-db clear-test-expression-language-caches ## A php framework for autotesting business expectations
	APP_ENV=test APP_DEBUG=0 $(DOCKER_COMPOSE) up --detach --wait php database redis mailer localstack kafka
	$(EXEC_ENV) $(BEHAT_ENV) $(BEHAT)

integration-tests: setup-test-db ## Run integration tests
	$(RUN_TESTS_COVERAGE) --testsuite=Integration

memory-tests: setup-test-db ## Run memory leak tests with 100% suite coverage and endpoint inventory enforcement
	@echo "Running memory leak tests with strict inventory and coverage requirements..."
	@bash -c 'set -o pipefail; $(RUN_MEMORY_TESTS_COVERAGE) 2>&1 | tee /tmp/phpunit_memory_output.txt'; \
	status=$$?; \
	if [ $$status -ne 0 ]; then \
		echo "❌ TEST FAILURE: Some memory leak tests failed"; \
		exit $$status; \
	fi
	@coverage=$$(sed 's/\x1b\[[0-9;]*m//g' /tmp/phpunit_memory_output.txt | grep -a "^  Lines:" | awk '{print $$2}' | sed 's/%//' | head -1); \
	if [ -n "$$coverage" ]; then \
		if [ $$(echo "$$coverage < 100" | bc -l) -eq 1 ]; then \
			echo "❌ COVERAGE FAILURE: Memory suite line coverage is $$coverage%, but 100% is required. Please cover all memory test lines and keep endpoint inventory complete"; \
			exit 1; \
		else \
			echo "✅ COVERAGE SUCCESS: Memory suite line coverage is $$coverage%"; \
		fi; \
	else \
		echo "❌ ERROR: Could not parse memory suite coverage from output"; \
		exit 1; \
	fi

cache-performance-tests: setup-test-db ## Run cache performance integration tests
	$(EXEC_ENV) $(PHPUNIT) tests/Integration/User/Infrastructure/Repository/CachePerformanceTest.php --testdox

tests-with-coverage: ## Run tests with coverage
	$(RUN_TESTS_COVERAGE) --coverage-clover /coverage/coverage.xml

setup-test-db: ## Create database for testing purposes
	$(SYMFONY_TEST_ENV) c:c
	$(SYMFONY_TEST_ENV_NODEBUG) c:c
	@echo "Recreating MongoDB schema for testing..."
	@$(SYMFONY_TEST_ENV) doctrine:mongodb:schema:drop 2>&1 || true
	$(SYMFONY_TEST_ENV) doctrine:mongodb:schema:create
	@echo "Ensuring JWT keypair exists for test environment..."
	$(SYMFONY_TEST_ENV) lexik:jwt:generate-keypair --skip-if-exists
	@echo "Seeding test OAuth client..."
	$(SYMFONY_TEST_ENV) app:seed-test-oauth-client
	@echo "✅ Test database ready"

clear-test-expression-language-caches:
	$(SYMFONY_TEST_ENV) cache:pool:clear cache.validator_expression_language
	$(SYMFONY_TEST_ENV) cache:pool:clear cache.security_expression_language
	$(SYMFONY_TEST_ENV) cache:pool:clear cache.security_is_granted_attribute_expression_language
	$(SYMFONY_TEST_ENV) cache:pool:clear cache.security_is_csrf_token_valid_attribute_expression_language

setup-load-test-db: ## Create database for load testing purposes
	$(SYMFONY_LOAD_TEST_ENV) c:c
	$(SYMFONY_LOAD_TEST_ENV_NODEBUG) c:c
	@echo "Recreating MongoDB schema for load testing..."
	@$(SYMFONY_LOAD_TEST_ENV) doctrine:mongodb:schema:drop --skip-search-indexes 2>&1 || true
	$(SYMFONY_LOAD_TEST_ENV) doctrine:mongodb:schema:create --skip-search-indexes
	@echo "Ensuring JWT keypair exists for load-test environment..."
	$(SYMFONY_LOAD_TEST_ENV) lexik:jwt:generate-keypair --skip-if-exists
	@echo "Seeding test OAuth client..."
	$(SYMFONY_LOAD_TEST_ENV) app:seed-test-oauth-client
	@echo "✅ Load-test database ready"

all-tests: unit-tests integration-tests behat ## Run unit, integration and e2e tests

LOAD_TEST_PREPARE_OAUTH_CLIENT = LOAD_TEST_COMPOSE_PROJECT="$(LOAD_TEST_COMPOSE_PROJECT)" LOAD_TEST_COMPOSE_FILE="docker-compose.load-tests.yml" LOAD_TEST_CONFIG_FILE="$(LOAD_TEST_CONFIG)" LOAD_TEST_API_PORT="$(LOAD_TEST_API_PORT)" LOAD_TEST_MAILCATCHER_SMTP_PORT="$(LOAD_TEST_MAILCATCHER_SMTP_PORT)" LOAD_TEST_MAILCATCHER_HTTP_PORT="$(LOAD_TEST_MAILCATCHER_HTTP_PORT)" tests/Load/load-tests-prepare-oauth-client.sh
LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES = $(DOCKER_COMPOSE_LOAD_TEST) restart php && $(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php
LOAD_TEST_WAIT_OAUTH_CLIENT_POOL = LOAD_TEST_API_HOST=$(LOAD_TEST_API_HOST) LOAD_TEST_API_PORT=$(LOAD_TEST_API_PORT) LOAD_TEST_CONFIG_FILE="$(LOAD_TEST_CONFIG)" bash tests/Load/wait-for-oauth-client-pool.sh

smoke-load-tests: build-k6-docker ## Run load tests with minimal load
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	$(LOAD_TEST_RUNTIME_RECOVERY_ENV) tests/Load/run-smoke-load-tests.sh

average-load-tests: build-k6-docker ## Run load tests with average load
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	$(LOAD_TEST_RUNTIME_RECOVERY_ENV) tests/Load/run-average-load-tests.sh

stress-load-tests: build-k6-docker ## Run load tests with high load
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	$(LOAD_TEST_RUNTIME_RECOVERY_ENV) tests/Load/run-stress-load-tests.sh

spike-load-tests: build-k6-docker ## Run load tests with a spike of extreme load
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	$(LOAD_TEST_RUNTIME_RECOVERY_ENV) tests/Load/run-spike-load-tests.sh

load-tests: build-k6-docker ## Run load tests
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	$(LOAD_TEST_RUNTIME_RECOVERY_ENV) tests/Load/run-load-tests.sh

memory-load-soak-tests: build-k6-docker ## Run repeated worker-mode smoke load tests and fail on leak signals
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	MEMORY_SOAK_ROUNDS=$(MEMORY_SOAK_ROUNDS) MEMORY_SOAK_WARMUP_ROUNDS=$(MEMORY_SOAK_WARMUP_ROUNDS) MEMORY_SOAK_SETTLE_SECONDS=$(MEMORY_SOAK_SETTLE_SECONDS) WORKER_MEMORY_STEP_TOLERANCE_KB=$(WORKER_MEMORY_STEP_TOLERANCE_KB) WORKER_MEMORY_TOTAL_GROWTH_TOLERANCE_KB=$(WORKER_MEMORY_TOTAL_GROWTH_TOLERANCE_KB) MEMORY_SOAK_SCENARIOS="$(MEMORY_SOAK_SCENARIOS)" tests/Load/run-worker-memory-soak.sh

memory-load-soak-tests-full: build-k6-docker ## Run exhaustive worker-mode smoke load tests across every load scenario
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	MEMORY_SOAK_ROUNDS=$(MEMORY_SOAK_ROUNDS) MEMORY_SOAK_WARMUP_ROUNDS=$(MEMORY_SOAK_WARMUP_ROUNDS) MEMORY_SOAK_SETTLE_SECONDS=$(MEMORY_SOAK_SETTLE_SECONDS) WORKER_MEMORY_STEP_TOLERANCE_KB=$(WORKER_MEMORY_STEP_TOLERANCE_KB) WORKER_MEMORY_TOTAL_GROWTH_TOLERANCE_KB=$(WORKER_MEMORY_TOTAL_GROWTH_TOLERANCE_KB) MEMORY_SOAK_SCENARIOS="$$(./tests/Load/get-worker-memory-soak-scenarios.sh | paste -sd, -)" tests/Load/run-worker-memory-soak.sh

execute-load-tests-script: build-k6-docker ## Execute single load test scenario.
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) setup-load-test-db
	$(LOAD_TEST_PREPARE_OAUTH_CLIENT)
	$(LOAD_TEST_REFRESH_PHP_AFTER_FIXTURES)
	$(LOAD_TEST_WAIT_OAUTH_CLIENT_POOL)
	tests/Load/execute-load-test.sh $(scenario) $(or $(runSmoke),true) $(or $(runAverage),true) $(or $(runStress),true) $(or $(runSpike),true)

cache-performance-load-tests: build-k6-docker ## Run cache performance K6 load tests
	$(DOCKER_COMPOSE_LOAD_TEST) up --detach --wait php database redis mailer localstack kafka
	tests/Load/execute-load-test.sh cachePerformance true false false false

build-k6-docker:
	$(DOCKER) build -t k6 -f ./tests/Load/Dockerfile .

build-spectral-docker:
	$(DOCKER) build -t user-service-spectral -f ./docker/spectral/Dockerfile .

infection: ## Run mutations test.
	$(EXEC_PHP_TEST_ENV_NOTTY) sh -lc 'set -eu; \
		export XDEBUG_MODE=coverage; \
		rm -rf $(INFECTION_COVERAGE_DIR); \
		mkdir -p $(INFECTION_COVERAGE_DIR)/coverage-xml; \
		php -d memory_limit=-1 ./vendor/bin/phpunit --testsuite=Unit --coverage-xml=$(INFECTION_COVERAGE_DIR)/coverage-xml --log-junit=$(INFECTION_COVERAGE_DIR)/junit.xml --order-by=defects,random; \
		php -d memory_limit=-1 $(INFECTION) --configuration=infection.json5 --coverage=$(INFECTION_COVERAGE_DIR) --skip-initial-tests --test-framework-options="--testsuite=Unit" --show-mutations --log-verbosity=all -j$(INFECTION_THREADS) --min-msi=100 --min-covered-msi=100 --with-uncovered'

create-oauth-client: ## Run mutation testing
	$(EXEC_PHP) sh -c 'bin/console league:oauth2-server:create-client $(clientName)'

cache-clear: ## Clears and warms up the application cache for a given environment and debug mode
	$(SYMFONY) c:c

install: composer.lock ## Install vendors according to the current composer.lock file
	@$(COMPOSER) install --no-progress --prefer-dist --optimize-autoloader

update: ## Update vendors according to the current composer.json file
	@$(COMPOSER) update --no-progress --prefer-dist --optimize-autoloader

cache-warmup: ## Warmup the Symfony cache
	@$(SYMFONY) cache:warmup

purge: ## Purge cache and logs
	@rm -rf var/cache/* var/logs/*

up: ## Start the docker hub (PHP, caddy)
	$(DOCKER_COMPOSE) up --detach

build: ## Builds the images (PHP, caddy)
	$(DOCKER_COMPOSE) build --pull --no-cache

down: ## Stop the docker hub
	$(DOCKER_COMPOSE) down --remove-orphans

sh: ## Log to the docker container
	@echo "Connecting to user-service PHP container..."
	@$(EXEC_PHP) sh

logs: ## Show all logs
	@$(DOCKER_COMPOSE) logs

new-logs: ## Show live logs
	@$(DOCKER_COMPOSE) logs --tail=0 --follow

start: ## Start docker
	$(DOCKER_COMPOSE) up --detach --wait php database redis mailer localstack kafka
	$(MAKE) build-spectral-docker

start-memory-tests: ## Start only services required for memory leak tests
	$(DOCKER_COMPOSE) up --detach --wait php database redis mailer localstack kafka

ps: ## Check docker containers
	$(DOCKER_COMPOSE) ps

stop: ## Stop docker and the Symfony binary server
	$(DOCKER_COMPOSE) stop

commands: ## List all Symfony commands
	@$(SYMFONY) list

doctrine-migrations-migrate: ## Apply database migrations (MongoDB ODM uses schema management instead)
	@echo "Note: MongoDB ODM does not use traditional migrations."
	@echo "Schema is managed via doctrine:mongodb:schema:create/update commands."
	@echo "For test database setup, use: make setup-test-db"

doctrine-migrations-generate: ## Generate migration file (MongoDB ODM uses schema management instead)
	@echo "Note: MongoDB ODM does not use traditional migrations."
	@echo "Schema changes are managed automatically via Doctrine ODM mappings."
	@echo "To update schema: make setup-test-db (for tests) or manually run doctrine:mongodb:schema:update"

load-fixtures: ## Build the DB, control the schema validity, load fixtures and check the migration status
	@echo "Clearing MongoDB metadata cache..."
	@$(SYMFONY) doctrine:mongodb:cache:clear-metadata
	@echo "Recreating MongoDB schema..."
	@$(SYMFONY) doctrine:mongodb:schema:drop 2>&1 || true
	@$(SYMFONY) doctrine:mongodb:schema:create
	@echo "Loading fixtures..."
	@$(SYMFONY) doctrine:mongodb:fixtures:load --no-interaction
	@echo "✅ Fixtures loaded successfully"

reset-db: ## Recreate the database schema for ephemeral test runs
	@echo "Clearing MongoDB metadata cache..."
	@$(SYMFONY) doctrine:mongodb:cache:clear-metadata 2>&1 || true
	@echo "Recreating MongoDB schema..."
	@$(SYMFONY) doctrine:mongodb:schema:drop 2>&1 || true
	@$(SYMFONY) doctrine:mongodb:schema:create
	@echo "Seeding Schemathesis test data..."
	@$(SYMFONY) app:seed-schemathesis-data
	@echo "✅ Database reset complete"

passkey-production-readiness: ## Update MongoDB indexes and assert passkey production readiness prerequisites
	@echo "Updating MongoDB indexes for passkey production readiness..."
	@$(SYMFONY_PROD_ENV_NODEBUG) doctrine:mongodb:schema:update --skip-search-indexes
	@$(SYMFONY_PROD_ENV_NODEBUG) app:passkey:assert-production-readiness

passkey-test-readiness: ## Assert passkey readiness prerequisites against the test schema
	@$(SYMFONY_TEST_ENV) app:passkey:assert-production-readiness

passkey-ci-production-readiness: ## Assert passkey readiness in prod mode with CI-safe production env values
	@$(DOCKER_COMPOSE) exec -T database sh -c 'mongosh --quiet -u "$$MONGO_INITDB_ROOT_USERNAME" -p "$$MONGO_INITDB_ROOT_PASSWORD" --authenticationDatabase admin --eval "$$0"' '$(PASSKEY_CI_DB_USER_SCRIPT)'
	@$(DOCKER_COMPOSE) exec $(PASSKEY_CI_PRODUCTION_ENV) \
		-e OAUTH_ENCRYPTION_KEY \
		-e TWO_FACTOR_ENCRYPTION_KEY \
		php bin/console doctrine:mongodb:schema:update --skip-search-indexes
	@$(DOCKER_COMPOSE) exec $(PASSKEY_CI_PRODUCTION_ENV) \
		-e OAUTH_ENCRYPTION_KEY \
		-e TWO_FACTOR_ENCRYPTION_KEY \
		php bin/console app:passkey:assert-production-readiness

update-public-suffix-list: ## Refresh the passkey Public Suffix List data from the official source
	curl -fsSL https://publicsuffix.org/list/public_suffix_list.dat -o config/passkey/public_suffix_list.dat

coverage-html: ## Create the code coverage report with PHPUnit
	$(DOCKER_COMPOSE) exec -e XDEBUG_MODE=coverage php php -d memory_limit=-1 vendor/bin/phpunit --coverage-html=coverage/html

coverage-xml: ## Create the code coverage report with PHPUnit
	$(DOCKER_COMPOSE) exec -e XDEBUG_MODE=coverage php php -d memory_limit=-1 vendor/bin/phpunit --coverage-clover coverage/coverage.xml

generate-openapi-spec:
	$(EXEC_PHP) php bin/console api:openapi:export --yaml --output=.github/openapi-spec/spec.yaml
	@if command -v npx >/dev/null 2>&1; then \
		if [ ! -w .github/openapi-spec/spec.yaml ]; then \
			$(EXEC_PHP) chown "$$(id -u):$$(id -g)" .github/openapi-spec/spec.yaml 2>/dev/null || true; \
		fi; \
		if [ ! -w .github/openapi-spec/spec.yaml ] && command -v sudo >/dev/null 2>&1; then \
			sudo -n chown "$$(id -u):$$(id -g)" .github/openapi-spec/spec.yaml 2>/dev/null || true; \
		fi; \
		if [ -w .github/openapi-spec/spec.yaml ]; then \
			npx --yes prettier@3.5.3 --write --ignore-path /dev/null .github/openapi-spec/spec.yaml; \
		else \
			echo "Skipping OpenAPI spec formatting because .github/openapi-spec/spec.yaml is not writable"; \
		fi; \
	else \
		echo "Skipping OpenAPI spec formatting because 'npx' is not available; install Node.js to keep spec formatting consistent"; \
	fi

validate-openapi-spec: generate-openapi-spec build-spectral-docker ## Generate and lint the OpenAPI spec with Spectral
	./scripts/validate-openapi-spec.sh

validate-configuration: ## Validate configuration structure and detect locked file modifications
	./scripts/validate-configuration.sh

check-workflow-secret-isolation: ## Fail when a pull_request workflow mixes privileged credentials with untrusted code (optional: WORKFLOWS_DIR=<dir>)
	$(EXEC_ENV) php scripts/check-workflow-secret-isolation.php $(WORKFLOWS_DIR)

openapi-diff: generate-openapi-spec ## Compare the generated OpenAPI spec against the base reference using OpenAPI Diff
	./scripts/openapi-diff.sh $(or $(base_ref),origin/main)

schemathesis-validate: reset-db generate-openapi-spec ## Validate the running API against the OpenAPI spec with Schemathesis
	SCHEMATHESIS_IMAGE=$(SCHEMATHESIS_IMAGE) SCHEMATHESIS_API_PORT=$(SCHEMATHESIS_API_PORT) SCHEMATHESIS_BASE_URL=$(SCHEMATHESIS_BASE_URL) ./scripts/schemathesis-validate.sh

generate-graphql-spec:
	$(EXEC_PHP) php bin/console api:graphql:export --output=.github/graphql-spec/spec

start-prod-loadtest: ## Start production environment with load testing capabilities
	$(DOCKER_COMPOSE) -f docker-compose.loadtest.yml up --detach

stop-prod-loadtest: ## Stop production load testing environment
	$(DOCKER_COMPOSE) -f docker-compose.loadtest.yml down --remove-orphans

ci: ci-preflight ## Run comprehensive CI checks with stable resource usage (excludes bats and load tests)
	@echo "🚀 Running static checks in parallel..."
	@$(MAKE) -j2 --output-sync=target ci-static-analysis ci-deptrac
	@echo "🧪 Running tests and API validation..."
	@$(MAKE) ci-tests-and-openapi
	@echo "🧬 Running mutation testing..."
	@$(MAKE) ci-mutation
	@echo ""
	@echo "✅ CI checks successfully passed!"

ci-preflight: ## Run mutating checks sequentially (code style, quality)
	@echo "🎨 Preflight: fixing code style and running quality checks..."
	@$(MAKE) phpcsfixer
	@$(MAKE) phpinsights

ci-static-analysis:
	@$(MAKE) composer-validate
	@$(MAKE) check-requirements
	@$(MAKE) check-security
	@$(MAKE) validate-configuration
	@$(MAKE) check-workflow-secret-isolation
	@$(MAKE) check-jwt-key-permissions
	@$(MAKE) psalm
	@$(MAKE) psalm-security

ci-deptrac:
	@$(MAKE) deptrac

ci-mutation:
	@$(MAKE) infection

ci-tests-and-openapi:
	@$(MAKE) setup-test-db
	@$(MAKE) passkey-test-readiness
	@$(MAKE) passkey-ci-production-readiness
	@$(MAKE) unit-tests
	@$(MAKE) integration-tests
	@$(MAKE) behat
	@$(MAKE) generate-openapi-spec
	@$(MAKE) openapi-diff
	@$(MAKE) validate-openapi-spec
	@$(MAKE) schemathesis-validate

ci-sequential: ## Run CI checks sequentially (fallback if parallel execution has issues)
	@echo "🚀 Running comprehensive CI checks (sequential mode)..."
	@failed_checks=""; \
	echo "1️⃣  Validating composer.json and composer.lock..."; \
	if ! make composer-validate; then failed_checks="$$failed_checks\n❌ composer validation"; fi; \
	echo "2️⃣  Checking Symfony requirements..."; \
	if ! make check-requirements; then failed_checks="$$failed_checks\n❌ Symfony requirements check"; fi; \
	echo "3️⃣  Running security analysis..."; \
	if ! make check-security; then failed_checks="$$failed_checks\n❌ security analysis"; fi; \
	echo "4️⃣  Validating locked configuration files..."; \
	if ! make validate-configuration; then failed_checks="$$failed_checks\n❌ configuration validation"; fi; \
	if ! make check-workflow-secret-isolation; then failed_checks="$$failed_checks\n❌ workflow secret isolation"; fi; \
	echo "5️⃣  Fixing code style with PHP CS Fixer..."; \
	if ! make phpcsfixer; then failed_checks="$$failed_checks\n❌ PHP CS Fixer"; fi; \
	echo "6️⃣  Running static analysis with Psalm..."; \
	if ! make psalm; then failed_checks="$$failed_checks\n❌ Psalm static analysis"; fi; \
	echo "7️⃣  Running security taint analysis..."; \
	if ! make psalm-security; then failed_checks="$$failed_checks\n❌ Psalm security analysis"; fi; \
	echo "8️⃣  Running code quality analysis with PHPMD..."; \
	if ! make phpmd; then failed_checks="$$failed_checks\n❌ PHPMD quality analysis"; fi; \
	echo "9️⃣  Running code quality analysis with PHPInsights..."; \
	if ! make phpinsights; then failed_checks="$$failed_checks\n❌ PHPInsights quality analysis"; fi; \
		echo "🔟  Validating architecture with Deptrac..."; \
		if ! make deptrac; then failed_checks="$$failed_checks\n❌ Deptrac architecture validation"; fi; \
		echo "1️⃣1️⃣ Running complete test suite (unit, integration, e2e)..."; \
		if ! make setup-test-db; then failed_checks="$$failed_checks\n❌ test database setup"; fi; \
		if ! make passkey-test-readiness; then failed_checks="$$failed_checks\n❌ passkey readiness"; fi; \
		if ! make passkey-ci-production-readiness; then failed_checks="$$failed_checks\n❌ production passkey readiness"; fi; \
		if ! make unit-tests; then failed_checks="$$failed_checks\n❌ unit tests"; fi; \
	if ! make integration-tests; then failed_checks="$$failed_checks\n❌ integration tests"; fi; \
	if ! make behat; then failed_checks="$$failed_checks\n❌ Behat e2e tests"; fi; \
	echo "1️⃣2️⃣ Running mutation testing with Infection..."; \
	if ! make infection; then failed_checks="$$failed_checks\n❌ mutation testing"; fi; \
	echo "1️⃣3️⃣ Checking OpenAPI backward compatibility..."; \
	if ! make openapi-diff; then failed_checks="$$failed_checks\n❌ OpenAPI diff"; fi; \
	echo "1️⃣4️⃣ Validating OpenAPI specification..."; \
	if ! make validate-openapi-spec; then failed_checks="$$failed_checks\n❌ OpenAPI Spectral validation"; fi; \
	echo "1️⃣5️⃣ Running Schemathesis validation..."; \
	if ! make schemathesis-validate; then failed_checks="$$failed_checks\n❌ Schemathesis validation"; fi; \
	if [ -n "$$failed_checks" ]; then \
		echo ""; \
		echo "💥 CI checks completed with failures:"; \
		printf "$$failed_checks\n"; \
		echo ""; \
		echo "❌ CI checks failed! Please fix the above issues."; \
		exit 1; \
	else \
		echo "✅ CI checks successfully passed!"; \
	fi


pr-comments: ## Retrieve current unresolved comments for current PR (markdown format)
	@if ! command -v gh >/dev/null 2>&1; then \
		echo "Error: GitHub CLI (gh) is required but not installed."; \
		echo "Visit: https://cli.github.com/ for installation instructions"; \
		exit 1; \
	fi
	@if ! command -v jq >/dev/null 2>&1; then \
		echo "Error: jq is required but not installed."; \
		echo "Install via package manager (e.g., apt-get install jq, brew install jq)"; \
		exit 1; \
	fi
ifdef PR
	@echo "Retrieving current unresolved comments for PR #$(PR)..."
	@GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="false" \
		./scripts/get-pr-comments.sh "$(PR)" "$${FORMAT:-markdown}"
else
	@echo "Auto-detecting PR from current git branch..."
	@GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="false" \
		./scripts/get-pr-comments.sh "$${FORMAT:-markdown}"
endif

pr-comments-current: ## Retrieve only NON-OUTDATED unresolved comments (markdown format)
	@if ! command -v gh >/dev/null 2>&1; then \
		echo "Error: GitHub CLI (gh) is required but not installed."; \
		echo "Visit: https://cli.github.com/ for installation instructions"; \
		exit 1; \
	fi
	@if ! command -v jq >/dev/null 2>&1; then \
		echo "Error: jq is required but not installed."; \
		echo "Install via package manager (e.g., apt-get install jq, brew install jq)"; \
		exit 1; \
	fi
ifdef PR
	@echo "Retrieving current (non-outdated) unresolved comments for PR #$(PR)..."
	@GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="false" \
		./scripts/get-pr-comments.sh "$(PR)" "$${FORMAT:-markdown}"
else
	@echo "Auto-detecting PR from current git branch..."
	@GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="false" \
		./scripts/get-pr-comments.sh "$${FORMAT:-markdown}"
endif

pr-comments-all: ## Retrieve all unresolved comments, including outdated, for a GitHub Pull Request
	@if ! command -v gh >/dev/null 2>&1; then \
		echo "Error: GitHub CLI (gh) is required but not installed."; \
		echo "Visit: https://cli.github.com/ for installation instructions"; \
		exit 1; \
	fi
	@if ! command -v jq >/dev/null 2>&1; then \
		echo "Error: jq is required but not installed."; \
		echo "Install via package manager (e.g., apt-get install jq, brew install jq)"; \
		exit 1; \
	fi
ifdef PR
	@echo "Retrieving ALL unresolved comments for PR #$(PR)..."
	@GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="$${INCLUDE_OUTDATED:-true}" VERBOSE="$${VERBOSE:-false}" \
		./scripts/get-pr-comments.sh "$(PR)" "$${FORMAT:-text}"
else
	@GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="$${INCLUDE_OUTDATED:-true}" VERBOSE="$${VERBOSE:-false}" \
		./scripts/get-pr-comments.sh "$${FORMAT:-text}"
endif

pr-comments-to-file: ## Fetch current unresolved PR comments and save to pr-comments-errors.txt
	@if ! command -v gh >/dev/null 2>&1; then \
		echo "Error: GitHub CLI (gh) is required but not installed."; \
		echo "Visit: https://cli.github.com/ for installation instructions"; \
		exit 1; \
	fi
	@if ! command -v jq >/dev/null 2>&1; then \
		echo "Error: jq is required but not installed."; \
		echo "Install via package manager (e.g., apt-get install jq, brew install jq)"; \
		exit 1; \
	fi
	@output_file="$${OUTPUT_FILE:-pr-comments-errors.txt}"; \
	if [ -f "$$output_file" ]; then \
		echo "⚠️  File $$output_file already exists. Creating backup..."; \
		mv "$$output_file" "$$output_file.backup.$$(date +%Y%m%d_%H%M%S)"; \
	fi; \
	{ \
		echo "========================================"; \
		echo "PR Comments and Errors Report"; \
		echo "Generated: $$(date '+%Y-%m-%d %H:%M:%S')"; \
		echo "========================================"; \
		echo ""; \
	} > "$$output_file"; \
	if [ -n "$(PR)" ]; then \
		if ! GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="$${INCLUDE_OUTDATED:-false}" VERBOSE="false" \
			./scripts/get-pr-comments.sh "$(PR)" "text" >> "$$output_file" 2>&1; then \
			echo "⚠️  Warning: Failed to fetch PR comments, check error output above" >> "$$output_file"; \
			echo "❌ Failed to fetch PR comments for PR #$(PR)"; \
		fi; \
	else \
		if ! GITHUB_HOST="$(GITHUB_HOST)" INCLUDE_OUTDATED="$${INCLUDE_OUTDATED:-false}" VERBOSE="false" \
			./scripts/get-pr-comments.sh "text" >> "$$output_file" 2>&1; then \
			echo "⚠️  Warning: Failed to fetch PR comments, check error output above" >> "$$output_file"; \
			echo "❌ Failed to fetch PR comments from current branch"; \
		fi; \
	fi; \
	comment_count=$$(grep -c "^Comment ID:" "$$output_file" || echo "0"); \
	echo "" >> "$$output_file"; \
	echo "========================================" >> "$$output_file"; \
	echo "Report Summary:" >> "$$output_file"; \
	echo "Total Comments Found: $$comment_count" >> "$$output_file"; \
	echo "Report saved to: $$output_file" >> "$$output_file"; \
	echo "========================================" >> "$$output_file"; \
	if [ "$$comment_count" -gt 0 ]; then \
		echo "✅ Report successfully saved to: $$output_file"; \
		echo "📊 Total comments found: $$comment_count"; \
		cat "$$output_file"; \
	else \
		echo "ℹ️  No unresolved comments found"; \
		echo "📄 Report saved to: $$output_file"; \
	fi

test-poc-publisher: ## Verify the offline TEST image publisher contracts.
	python3 -B -m unittest discover -s tests/CLI -p 'test_poc_*.py'
