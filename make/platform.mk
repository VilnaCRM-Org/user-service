# The library chart of the platform (deploy/helm/user-service/Chart.yaml). Every target that renders the chart needs it in
# charts/, which git ignores. No target of its own: the archive is a file that the targets below depend on.

HELM_LIBRARY_VERSION := $(shell sed -n '/^dependencies:/,/^[a-z]/s/^ *version: *//p' "$(HELM_CHART_DIR)/Chart.yaml" 2>/dev/null)
HELM_LIBRARY := $(HELM_CHART_DIR)/charts/vilna-service-$(HELM_LIBRARY_VERSION).tgz

$(HELM_LIBRARY): $(HELM_CHART_DIR)/vilna-service.digest $(HELM_CHART_DIR)/Chart.yaml
	scripts/service/chart-library.sh "$(HELM_CHART_DIR)"

helm-test observability-lint: $(HELM_LIBRARY)
