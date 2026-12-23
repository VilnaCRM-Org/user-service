#!/usr/bin/env python3
"""Writes a promtool test of the dashboard panels that pick pods, from the expressions of the dashboard itself.

The panels select by the object names of the chart, which hold "user-service" unless a name is overridden or cut, and
fall back to the pods that Prometheus scrapes. Usage: dashboard-test.py <dashboard.json> <out.test.yaml>
"""
import json
import sys

POD_A = 'namespace="users",pod="%s"'


def panels(entries):
    for panel in entries:
        yield panel
        yield from panels(panel.get("panels", []))


def release(web, worker):
    """Two web pods (ready, not ready), a worker pod, each restarted once a minute, and a pod of another service."""
    pods = [(f"{web}-7c9-a", "true", f'service="{web}-metrics"'), (f"{web}-7c9-b", "false", f'service="{web}-metrics"'),
            (f"{worker}-5d4-c", "true", 'app_kubernetes_io_component="worker-outbox"'), ("billing-web-1f2-z", "true", "")]
    series = []
    for name, ready, scraped in pods:
        pod = POD_A % name
        owner = name.rsplit("-", 1)[0]
        series += [(f'kube_pod_owner{{{pod},owner_kind="ReplicaSet",owner_name="{owner}"}}', "1x20"),
                   (f'kube_pod_status_ready{{{pod},condition="{ready}"}}', "1x20"),
                   (f"kube_pod_container_status_restarts_total{{{pod}}}", "0+1x20")]
        if scraped:
            series.append((f"up{{{pod},{scraped}}}", "1x20"))
    return [{"series": s, "values": v} for s, v in series], [name for name, _, _ in pods[:3]]


def case(expr, service, samples):
    for name, value in (("$namespace", "users"), ("$service", service), ("$__rate_interval", "5m")):
        expr = expr.replace(name, value)
    return {"expr": expr, "eval_time": "10m", "exp_samples": samples}


def main(argv):
    dashboard = json.loads(open(argv[1], encoding="utf-8").read())
    targets = {p.get("title"): [t["expr"] for t in p.get("targets", [])] for p in panels(dashboard["panels"])}
    tests = []
    # A release with an overridden name, and one with the default names.
    for web, worker in (("accounts-web", "accounts-worker-outbox"),
                        ("rel-user-service-web", "rel-user-service-worker-outbox")):
        series, pods = release(web, worker)
        service = f"{web}-metrics"
        one = [{"labels": "{}", "value": 1}]
        ready, not_ready = targets["Web readiness (pool and Valkey dependencies)"]
        restarts = [{"labels": f'{{pod="{pod}"}}', "value": 5} for pod in sorted(pods)]
        cases = [case(targets["Web pods ready"][0], service, one), case(ready, service, one),
                 case(not_ready, service, one),
                 case(f'round({targets["Worker and web restarts"][0]})', service, restarts)]
        if "user-service" not in web:
            workers = [{"labels": '{deployment="worker-outbox"}', "value": 1}]
            cases.append(case(targets["Workers available"][0], service, workers))
        tests.append({"interval": "1m", "name": f"dashboard panels of {web}", "input_series": series,
                      "promql_expr_test": cases})
    with open(argv[2], "w", encoding="utf-8") as out:
        json.dump({"evaluation_interval": "1m", "tests": tests}, out, indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
