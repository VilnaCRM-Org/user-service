# Targets of this service that the template does not have. Documented in docs/make-targets-service.md.

.PHONY: pooler-safety migration-lint integration-tests-pooler

pooler-safety: ## Fail when SQL in the sources or migrations needs session state behind a transaction pooler
	python3 scripts/service/pooler-safety.py

migration-lint: ## Fail when a migration drops, renames, narrows a type or adds NOT NULL without a default
	python3 scripts/service/migration-lint.py

integration-tests-pooler: ensure-deps setup-test-db ## Run the integration tests through PgBouncer in transaction mode
	$(DOCKER_COMPOSE) --profile pooler up --detach --wait --no-recreate pooler
	$(EXEC) $(TEST_ENV) sh -c 'DATABASE_URL="postgres://$$DB_TEST_USER:$$DB_TEST_PASSWORD@$$DB_HOST:$$POOLER_PORT/$${DB_NAME}_test" exec $(INTEGRATION_CMD)'
