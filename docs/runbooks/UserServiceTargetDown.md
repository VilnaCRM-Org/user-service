# UserServiceTargetDown

A web pod does not answer its metrics scrape.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

Prometheus gets no answer from the management port (9090, the metrics path) of a web pod for 5 minutes. The pod may be down, the port closed or a NetworkPolicy may block Prometheus.

## Impact

The pod's metrics are missing, so the SLO and the other alerts under-report. The pod may still serve traffic.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
```

```sh
kubectl -n $NS get pods -l app.kubernetes.io/component=web -o wide
kubectl -n $NS describe pod <pod> | sed -n '/Events/,$p'
kubectl -n $NS port-forward <pod> 9090:9090 &
curl -sSi --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | sed -n '1,10p'
kubectl -n $NS get networkpolicy
kubectl -n $NS get servicemonitor,svc ${FULL:?}-metrics
```

## Mitigation

- Pod crash-looping or not started: see `UserServicePodRestarting`.
- Pod running and `curl` works through the port-forward: the network blocks Prometheus. Check that the NetworkPolicy of the namespace admits the Prometheus namespace on port 9090, and that the ServiceMonitor labels match the `serviceMonitor.labels` of the chart values.
- Pod running and `curl` fails: the management listener did not start. Read `kubectl -n $NS logs <pod>` for `listening` and `serve failed`; restart the pod with `kubectl -n $NS delete pod <pod>`.
