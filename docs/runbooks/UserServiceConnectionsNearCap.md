# UserServiceConnectionsNearCap

A web pod holds nearly as many connections as its API listener accepts.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_http_open_connections` of one pod is above `observability.thresholds.openConnections` for 5 minutes. At `HTTP_MAX_CONNECTIONS` the listener accepts no new connection until one closes.

## Impact

None yet. At the limit new clients wait, the readiness probe included, so the pod leaves the Service; liveness uses the management port, so the pod is not restarted.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web
kubectl -n $NS port-forward <pod> 9090:9090 &
curl -s localhost:9090/metrics | grep -E 'http_open_connections|endpoint_operations_total'
```

Many connections with few requests point at clients or a gateway that keep connections open; many requests point at load or a slow dependency.

## Mitigation

- Load: add web replicas.
- Slow requests: fix the dependency first; `UserServiceWebNotReady` covers it.
- A gateway with a large connection pool: lower its pool, or raise `HTTP_MAX_CONNECTIONS` together with the memory limit and the alert threshold (see `HTTP_MAX_CONNECTIONS` in [environment.md](../environment.md)).
