#!/usr/bin/env python3
"""Writes a promtool test of the dashboard panels that pick pods, from the expressions of the dashboard itself.

The panels select by the object names of the chart, which hold "user-service" unless a name is overridden or cut, and
fall back to the scraped pods of the service. Usage: dashboard-test.py <dashboard.json> <out.test.yaml>
"""
import json
import sys

# A gauge that every process of the service exports from its start.
MARKER = "user_service_db_pool_max_connections"
# The two web pods that are ready, the one that is not, and the worker of a release.
PODS = ("7c9-a", "7c9-b", "7c9-c", "5d4-w")
DEPLOYMENT = "kube_deployment_status_replicas_available"
# Scraped pods of other applications in the namespace: with a Service, without one, and with a worker component.
FOREIGN = {"billing-web-1f2-z": {"service": "billing-metrics"}, "billing-job-1f2-y": {},
           "billing-worker-1f2-x": {"app_kubernetes_io_instance": "billing",
                                 "app_kubernetes_io_component": "worker-outbox"}}


def panels(entries):
    for panel in entries:
        yield panel
        yield from panels(panel.get("panels", []))


def selector(labels):
    return ",".join(f'{name}="{value}"' for name, value in labels.items())


def pod_series(name, ready, scraped, marked, listening=True):
    """What kube-state-metrics and Prometheus hold of a pod that restarts once a minute."""
    base = {"namespace": "users", "pod": name}
    pod = selector(base)
    owner = name.rsplit("-", 1)[0]
    series = [(f'kube_pod_owner{{{pod},owner_kind="ReplicaSet",owner_name="{owner}"}}', "1x20"),
              (f'kube_pod_status_ready{{{pod},condition="true"}}', f"{int(ready)}x20"),
              (f'kube_pod_status_ready{{{pod},condition="false"}}', f"{int(not ready)}x20"),
              (f"kube_pod_container_status_restarts_total{{{pod}}}", "0+1x20")]
    target = selector({**base, **scraped})
    # A pod whose process crashes answers no scrape any more: up drops to 0 and its own series end.
    series.append((f"up{{{target}}}", "1x20" if listening else "1x2 0x17"))
    if marked:
        series.append((f"{MARKER}{{{target}}}", "10x20" if listening else "10x2 stale"))
    return series


def release(web, worker, ready, listening=True, working=True, instance=None):
    """The names and series of a release whose web pods are ready as `ready` says; `instance` is its Helm name."""
    names = [f"{web}-{suffix}" for suffix in PODS[:3]] + [f"{worker}-{PODS[3]}"]
    worker_labels = {"app_kubernetes_io_instance": instance or web.removesuffix("-web"),
                     "app_kubernetes_io_component": "worker-outbox"}
    scraped = [{"service": f"{web}-metrics"}] * 3 + [worker_labels]
    series = []
    for name, is_ready, target in zip(names, (*ready, True), scraped):
        series += pod_series(name, is_ready, target, True, listening and (working or "service" in target))
    series.append((f'{DEPLOYMENT}{{namespace="users",deployment="{worker}"}}', f"{int(listening and working)}x20"))
    return names, series


def without(entry, *parts):
    """A release without the series that hold every one of `parts`."""
    names, series = entry
    return names, [s for s in series if not all(part in s[0] for part in parts)]


def case(expr, service, samples):
    for name, value in (("$namespace", "users"), ("$service", service), ("$__rate_interval", "5m")):
        expr = expr.replace(name, value)
    return {"expr": expr, "eval_time": "10m", "exp_samples": samples}


def number(value):
    return [{"labels": "{}", "value": value}]


def deployment(name, value):
    """A worker the panel shows by its Deployment: the name of the release holds the chart's."""
    return {"labels": f'{DEPLOYMENT}{{namespace="users",deployment="{name}"}}', "value": value}


def scraped(name, value):
    """A worker the panel shows by its scraped pods, under the release and the role."""
    return {"labels": f'{{deployment="{name}"}}', "value": value}


def scenario(targets, title, releases, service, shown, ready, workers):
    """The panels for `service`, with other applications beside the releases; `shown` are the pods of the releases."""
    series = [entry for _names, entries in releases for entry in entries]
    for name, labels in FOREIGN.items():
        series += pod_series(name, True, labels, False)
    ready_expr, not_ready_expr = targets["Web readiness (pool and Valkey dependencies)"]
    restarts = [{"labels": f'{{pod="{pod}"}}', "value": 5} for pod in sorted(shown)]
    cases = [case(targets["Web pods ready"][0], service, number(ready[0])),
             case(ready_expr, service, number(ready[0])), case(not_ready_expr, service, number(ready[1])),
             case(f'round({targets["Worker and web restarts"][0]})', service, restarts),
             case(targets["Workers available"][0], service, workers)]
    return {"interval": "1m", "name": title, "input_series": [{"series": s, "values": v} for s, v in series],
            "promql_expr_test": cases}


def main(argv):
    with open(argv[1], encoding="utf-8") as file:
        dashboard = json.load(file)
    targets = {p.get("title"): [t["expr"] for t in p.get("targets", [])] for p in panels(dashboard["panels"])}
    # The variables list what exports the marker: a release is selectable before its first request.
    for variable in dashboard["templating"]["list"]:
        query = variable.get("query")
        if isinstance(query, dict) and MARKER not in query["query"]:
            print(f"{argv[1]}: the variable {variable['name']} does not list the series of {MARKER}", file=sys.stderr)
            return 1
    accounts = release("accounts-web", "accounts-worker-outbox", (True, True, False))
    # The chart adds its own name to a release whose name lacks it, so the Deployment is not `<release>-<role>`.
    default = release("rel-user-service-web", "rel-user-service-worker-outbox", (True, True, False), instance="rel")
    down = release("accounts-web", "accounts-worker-outbox", (False, False, False))
    crashed = release("accounts-web", "accounts-worker-outbox", (False, False, False), listening=False)
    ledger = release("ledger-web", "ledger-worker-outbox", (True, False, False))
    stopped = release("accounts-web", "accounts-worker-outbox", (True, True, False), working=False)
    renamed, named = scraped("accounts-worker-outbox", 1), deployment("rel-user-service-worker-outbox", 1)
    # kube-state-metrics lacks the owner of the worker pod, or the availability of the Deployments.
    unowned = without(default, "kube_pod_owner{", f'pod="{default[0][3]}"')
    uncounted = without(default, DEPLOYMENT)
    tests = [
        scenario(targets, "a worker pod without an owner series", [unowned], ".*", default[0][:3], (2, 1), [named]),
        scenario(targets, "pod owners without Deployment availability", [uncounted], ".*", default[0], (2, 1),
                 [scraped("rel-worker-outbox", 1)]),
        scenario(targets, "a renamed release, all services", [accounts], ".*", accounts[0], (2, 1), [renamed]),
        scenario(targets, "a renamed release, its service", [accounts], "accounts-web-metrics", accounts[0], (2, 1),
                 [renamed]),
        scenario(targets, "a release with the default names", [default], ".*", default[0], (2, 1), [named]),
        scenario(targets, "no web pod is ready", [down], ".*", down[0], (0, 3), [renamed]),
        scenario(targets, "every worker of a renamed release is down", [stopped], ".*", stopped[0], (2, 1),
                 [scraped("accounts-worker-outbox", 0)]),
        scenario(targets, "every process of a renamed release crashes", [crashed], ".*", crashed[0], (0, 3),
                 [scraped("accounts-worker-outbox", 0)]),
        scenario(targets, "a renamed release beside one with the default names", [default, accounts], ".*",
                 default[0] + accounts[0], (4, 2), [named, renamed]),
        # The workers carry no label of the web service, so both releases' workers stay.
        scenario(targets, "one of two releases in a namespace", [accounts, ledger], "accounts-web-metrics",
                 accounts[0] + [ledger[0][3]], (2, 1), [renamed, scraped("ledger-worker-outbox", 1)]),
    ]
    with open(argv[2], "w", encoding="utf-8") as out:
        json.dump({"evaluation_interval": "1m", "tests": tests}, out, indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
