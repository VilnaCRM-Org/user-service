#!/usr/bin/env python3
"""Check a render of the chart against the limits of the VilnaCRM platform, a step of `make helm-test`.

Usage: helm template ... | platform-chart-check.py --env test|prod [--findings FILE]

`--findings` is the output of the offline admission checker of bootstrap-infrastructure (platform_chart_admission.py) for
the same render. It rejects a SealedSecret, although the platform delivers the secrets of a service as SealedSecrets, so
that one finding is expected; every other one fails. The rest is what that checker does not look at:

  * no object that the project of the service may not write (NetworkPolicy, ResourceQuota, LimitRange, Argo CD objects);
  * no AnalysisTemplate that creates a Job: the policies refuse a Job of the Rollouts controller;
  * the priority class of the environment on every pod, and only egress labels that the tenancy knows or is asked for;
  * the sizes fit the quota of the tenant size `small`, at the peak of a deploy: every steady pod, the reaper, and the canary
    pod or the largest hook Job (the hooks run before the canary starts and after it ended, one at a time). The surge
    pods of the workers wait for room when there is none.

Exit status: 0 clean, 1 findings, 2 usage error.
"""
import argparse
import math
import re
import sys

import yaml

# platform/tenancy/values.yaml of bootstrap-infrastructure, sizes.small: millicores, MiB, MiB, pods.
QUOTA = {"test": (500, 512, 1024, 10), "prod": (1000, 1024, 2048, 20)}
PRIORITY = {"test": {"vilna-test"}, "prod": {"vilna-prod", "vilna-batch"}}
FORBIDDEN = {"NetworkPolicy", "ResourceQuota", "LimitRange", "Namespace", "AppProject", "Application", "ApplicationSet"}
# `mail` is a class that the platform has yet to add for the mail catcher of the test environment (docs/platform.md).
CLASSES = {"test": {"databases", "valkey", "kafka", "flags", "mail"}, "prod": {"databases", "valkey", "kafka", "flags"}}
EXPECTED = re.compile(r"^AD005 SealedSecret/[a-z0-9-]+: bitnami\.com/v1alpha1 SealedSecret is not an admitted kind$")
UNITS = {"Ki": 1 / 1024, "Mi": 1, "Gi": 1024}


def cpu(value):
    text = str(value or 0)
    return float(text[:-1]) if text.endswith("m") else float(text) * 1000


def memory(value):
    text = str(value or 0)
    return float(text[:-2]) * UNITS[text[-2:]] if text[-2:] in UNITS else float(text) / 1024 / 1024


def pod_of(item):
    """The pod template of a workload, or None."""
    spec = item.get("spec") or {}
    if item["kind"] == "CronJob":
        spec = spec["jobTemplate"]["spec"]
    return spec.get("template") if item["kind"] in {"Rollout", "Deployment", "CronJob", "Job"} else None


def size(template):
    """CPU and memory that a pod requests, and its memory limit."""
    total = [0.0, 0.0, 0.0]
    for container in template["spec"]["containers"]:
        resources = container.get("resources") or {}
        requested, limits = resources.get("requests") or {}, resources.get("limits") or {}
        total[0] += cpu(requested.get("cpu"))
        total[1] += memory(requested.get("memory"))
        total[2] += memory(limits.get("memory"))
    return total


def surge_of(value, replicas):
    """The pods of a maxSurge, which is a number or a percentage of the replicas, rounded up."""
    text = str(value)
    return math.ceil(int(text[:-1]) * replicas / 100) if text.endswith("%") else int(text)


def peak(items):
    """CPU, memory request, memory limit and pods at the peak of a deploy."""
    maximum = {hpa["spec"]["scaleTargetRef"]["name"]: hpa["spec"]["maxReplicas"]
               for hpa in items if hpa["kind"] == "HorizontalPodAutoscaler"}
    total, extra = [0.0, 0.0, 0.0, 0], [[0.0, 0.0, 0.0]]
    for item in items:
        template = pod_of(item)
        if template is None:
            continue
        if item["kind"] == "Job":
            extra.append(size(template))
            continue
        count = 1
        if item["kind"] != "CronJob":
            count = maximum.get(item["metadata"]["name"], item["spec"].get("replicas", 1))
        if item["kind"] == "Rollout":
            surge = surge_of(item["spec"]["strategy"]["canary"]["maxSurge"], count)
            extra.append([surge * value for value in size(template)])
        total = [have + count * more for have, more in zip(total, [*size(template), 1])]
    largest = [max(values) for values in zip(*extra)]
    return [have + more for have, more in zip(total, [*largest, 1])]


def check(items, env, findings):
    problems = [line for line in findings if line.strip() and not EXPECTED.match(line.strip())]
    for item in items:
        name = f"{item['kind']}/{item['metadata']['name']}"
        if item["kind"] in FORBIDDEN:
            problems.append(f"{name}: the project of the service may not write this kind")
        if item["kind"] == "AnalysisTemplate":
            problems += [f"{name}: the metric {metric['name']} creates a Job, which the platform refuses"
                         for metric in item["spec"]["metrics"] if "job" in metric["provider"]]
        template = pod_of(item)
        if template is None:
            continue
        priority = template["spec"].get("priorityClassName")
        if priority not in PRIORITY[env]:
            problems.append(f"{name}: priority class {priority} is not one of {', '.join(sorted(PRIORITY[env]))}")
        prefix = "vilna.io/egress-"
        used = {key[len(prefix):] for key in template["metadata"]["labels"] if key.startswith(prefix)}
        problems += [f"{name}: unknown egress class {label}" for label in sorted(used - CLASSES[env])]
    for what, have, most in zip(("CPU request (m)", "memory request (Mi)", "memory limit (Mi)", "pods"), peak(items), QUOTA[env]):
        print(f"platform-chart-check: {env}: {what} {have:g} of {most}")
        if have > most:
            problems.append(f"{what}: a deploy needs {have:g}, the quota of the tenant size small is {most}")
    return problems


def main(argv):
    parser = argparse.ArgumentParser(description="Check a render of the chart against the limits of the platform.")
    parser.add_argument("--env", required=True, choices=sorted(QUOTA))
    parser.add_argument("--findings", type=argparse.FileType("r"), help="output of platform_chart_admission.py")
    args = parser.parse_args(argv)
    items = [item for item in yaml.safe_load_all(sys.stdin) if item]
    if not items:
        print("platform-chart-check: the render is empty", file=sys.stderr)
        return 2
    problems = check(items, args.env, args.findings.read().splitlines() if args.findings else [])
    for problem in problems:
        print(f"platform-chart-check: {problem}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
