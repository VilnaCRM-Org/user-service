# Targets of the service that the template does not provide. Included by the Makefile.

NO_EMF_PATTERN := cloudwatch|\bemf\b|embedded[ -]metric[ -]format|"_aws"|aws_emf

.PHONY: no-emf
no-emf: ## Fail on an EMF or CloudWatch string anywhere in the repository (legacy PHP and planning excluded)
	@if git grep --untracked -n -I -i -E '$(NO_EMF_PATTERN)' -- . ':(exclude)legacy' ':(exclude)specs' ':(exclude)_bmad' ':(exclude)bmalph' ':(exclude)make/service.mk' ':(exclude)tests/CLI/bats/no_emf.bats'; then \
		echo 'no-emf: the lines above name EMF or CloudWatch; metrics are exposed as Prometheus text (FR-18)' >&2; \
		exit 1; \
	fi
