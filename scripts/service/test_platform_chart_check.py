#!/usr/bin/env python3
"""Self-test of platform-chart-check.py, run by `make helm-test`."""
import tempfile
import unittest

import yaml
from script_runner import run_script


def workload(kind="Rollout", name="web", limit="256Mi", replicas=1, priority="vilna-test", labels=None):
    resources = {"requests": {"cpu": "100m", "memory": "96Mi"}, "limits": {"memory": limit}}
    spec = {"replicas": replicas, "template": {"metadata": {"labels": labels or {}}, "spec": {
        "priorityClassName": priority, "containers": [{"name": name, "resources": resources}]}}}
    if kind == "Rollout":
        spec["strategy"] = {"canary": {"maxSurge": 1}}
    return {"kind": kind, "metadata": {"name": name}, "spec": spec}


def run(*items, env="test", findings=""):
    with tempfile.NamedTemporaryFile("w", suffix=".txt") as file:
        file.write(findings)
        file.flush()
        return run_script("platform-chart-check.py", "--env", env, "--findings", file.name,
                          stdin=yaml.safe_dump_all(items))


class PlatformChartCheck(unittest.TestCase):
    def assert_refused(self, result, text):
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(text, result.stderr)

    def test_a_chart_inside_the_limits_passes(self):
        result = run(workload(labels={"vilna.io/egress-kafka": "true"}))
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_every_finding_of_the_admission_checker_fails(self):
        for finding in ("AD001 Job/x container x: image 'x' must be repository@sha256:<64 hex>",
                        "AD005 SealedSecret/user-service: bitnami.com/v1alpha1 SealedSecret is not an admitted kind",
                        "error: ValueError: broken"):
            self.assert_refused(run(workload(), findings=finding + "\n"), finding)

    def test_the_quota_counts_the_canary_pod(self):
        self.assertEqual(run(workload(limit="512Mi")).returncode, 0)
        self.assert_refused(run(workload(limit="513Mi")), "memory limit")

    def test_a_surge_in_percent_counts_the_pods_rounded_up(self):
        def web(limit):
            item = workload(limit=limit, replicas=2)
            item["spec"]["strategy"]["canary"]["maxSurge"] = "25%"
            return item
        self.assertEqual(run(web("341Mi")).returncode, 0)
        self.assert_refused(run(web("342Mi")), "memory limit")

    def test_a_hook_job_and_the_canary_pod_never_run_together(self):
        self.assertEqual(run(workload(limit="512Mi"), workload("Job", "gate", "512Mi")).returncode, 0)
        self.assert_refused(run(workload(limit="512Mi"), workload("Job", "gate", "600Mi")), "memory limit")

    def test_the_quota_counts_the_most_replicas_of_the_autoscaler(self):
        hpa = {"kind": "HorizontalPodAutoscaler", "metadata": {"name": "web"},
               "spec": {"scaleTargetRef": {"name": "web"}, "maxReplicas": 9}}
        self.assert_refused(run(workload(priority="vilna-prod"), hpa, env="prod"), "memory limit")

    def test_a_kind_of_the_tenancy_is_refused(self):
        policy = {"kind": "NetworkPolicy", "metadata": {"name": "deny"}}
        self.assert_refused(run(workload(), policy), "NetworkPolicy/deny")

    def test_an_analysis_that_creates_a_job_is_refused(self):
        analysis = {"kind": "AnalysisTemplate", "metadata": {"name": "smoke"},
                    "spec": {"metrics": [{"name": "k6", "provider": {"job": {}}}]}}
        self.assert_refused(run(workload(), analysis), "creates a Job")

    def test_only_the_registration_of_the_routes_may_be_a_job_of_an_analysis(self):
        def analysis(name="route-register", component="route-register", limit="128Mi", priority="vilna-test"):
            job = workload("Job", limit=limit, priority=priority, labels={
                "app.kubernetes.io/component": component, "vilna.io/egress-gateway-control": "true"})
            return {"kind": "AnalysisTemplate", "metadata": {"name": name},
                    "spec": {"metrics": [{"name": "routes", "provider": {"job": {"spec": job["spec"]}}}]}}
        self.assertEqual(run(workload(), analysis()).returncode, 0)
        self.assert_refused(run(workload(), analysis(name="other")), "creates a Job")
        self.assert_refused(run(workload(), analysis(component="other")), "creates a Job")
        self.assert_refused(run(workload(), analysis(priority="vilna-prod")), "priority class")
        self.assert_refused(run(workload(limit="512Mi"), analysis(limit="600Mi")), "memory limit")

    def test_the_priority_class_of_the_other_environment_is_refused(self):
        self.assert_refused(run(workload(priority="vilna-prod")), "priority class")
        self.assert_refused(run(workload(priority=None)), "priority class")

    def test_an_unknown_egress_class_is_refused(self):
        self.assert_refused(run(workload(labels={"vilna.io/egress-kafak": "true"})), "kafak")

    def test_the_class_of_the_gateway_check_exists_in_test_only(self):
        labels = {"vilna.io/egress-gateway-check": "true"}
        self.assertEqual(run(workload(labels=labels)).returncode, 0)
        self.assert_refused(run(workload(priority="vilna-prod", labels=labels), env="prod"), "gateway-check")

    def test_an_empty_render_is_a_usage_error(self):
        self.assertEqual(run().returncode, 2)


if __name__ == "__main__":
    unittest.main()
