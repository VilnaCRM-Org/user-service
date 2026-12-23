# UserServicePodRestarting

A container of the service restarts again and again.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

A container of a web or worker pod restarted more than twice in 30 minutes. Causes: an OOM kill (the memory limits are 512 Mi web, 256 Mi relays, 384 Mi consumer), a failing liveness probe, a worker that exits with status 1 when the broker or the database fails, or a bad configuration (status 2).

## Impact

Each restart drops in-flight work: web requests end at the drain, workers re-read the uncommitted records (at-least-once, so nothing is lost). A restart loop usually precedes `UserServiceWorkerUnavailable` or `UserServiceWebNotReady`.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
```

```sh
kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL
kubectl -n $NS describe pod <pod> | grep -A6 'Last State'     # Reason: OOMKilled, Error, and the exit code
kubectl -n $NS logs <pod> -c <container> --previous --tail=200
kubectl -n $NS top pod <pod> --containers
kubectl -n $NS get events --field-selector involvedObject.name=<pod>
```

## Mitigation

- `OOMKilled`: raise the memory limit of the role in the values (`resources`, `workers.outbox.resources`, `workers.outbox.mailResources`, `workers.events.resources`) and look for a leak (the soak scenarios of `tests/Load/` bound the memory).
- Exit status 2: a configuration problem; the log names the variable (`service check-config`).
- Exit status 1 of a worker: its dependency failed; see `UserServiceOutboxPublishFailures` and `UserServiceEventSubscriberFailures`.
- Liveness failures: the probe timings are in `probes` and `workers.probes` of the values; do not loosen them to hide a stuck loop.
- A restart that began with a release: roll the release back.
