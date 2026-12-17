# Targets of this service that the template does not have. Documented in docs/make-targets-service.md.

.PHONY: pooler-safety migration-lint integration-tests-pooler no-emf flags-lint routes-drift

pooler-safety: ## Fail when SQL in the sources or migrations needs session state behind a transaction pooler
	python3 scripts/service/pooler-safety.py

migration-lint: ## Fail when a migration drops, renames, narrows a type or adds NOT NULL without a default
	python3 scripts/service/migration-lint.py

flags-lint: ## Fail when a flag file has no default-off, a flag in use is removed or a step above 5 percent has no signed record
	sh scripts/service/flags-lint.sh

ROUTES_FILE := deploy/routes/user-service.json
ROUTES_EXPORT_CMD = cargo run --locked --quiet -p service -- routes-export

routes-drift: ## Fail when deploy/routes/user-service.json differs from the routes that the router serves
	@$(EXEC) $(ROUTES_EXPORT_CMD) | diff -u $(ROUTES_FILE) - || { echo 'routes-drift: $(ROUTES_FILE) is stale; regenerate it with: $(ROUTES_EXPORT_CMD) --output $(ROUTES_FILE)' >&2; exit 1; }

integration-tests-pooler: ensure-deps setup-test-db ## Run the integration tests through PgBouncer in transaction mode
	$(DOCKER_COMPOSE) --profile pooler up --detach --wait --no-recreate pooler
	$(EXEC) $(TEST_ENV) sh -c 'DATABASE_URL="postgres://$$DB_TEST_USER:$$DB_TEST_PASSWORD@$$DB_HOST:$$POOLER_PORT/$${DB_NAME}_test" exec $(INTEGRATION_CMD)'

NO_EMF_PATTERN := cloudwatch|\bemf\b|embedded[ -]metric[ -]format|"_aws"|aws_emf


no-emf: ## Fail on an EMF or CloudWatch string anywhere in the repository (legacy PHP and planning excluded)
	@if git grep --untracked -n -I -i -E '$(NO_EMF_PATTERN)' -- . ':(exclude)legacy' ':(exclude)specs' ':(exclude)_bmad' ':(exclude)bmalph' ':(exclude)make/service.mk' ':(exclude)tests/CLI/bats/no_emf.bats'; then \
		echo 'no-emf: the lines above name EMF or CloudWatch; metrics are exposed as Prometheus text (FR-18)' >&2; \
		exit 1; \
	fi
