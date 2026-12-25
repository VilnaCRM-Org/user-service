# UserServiceTokenLatency

Tokens are issued slowly.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt` (group `user-service.authentication`).

## Meaning

The 95th percentile of the requests to `/api/token` (the refresh of a session) or `/api/oauth/token` was above `observability.thresholds.tokenLatencySeconds` (0.5 s) for 10 minutes, with at least 20 requests in 10 minutes. The label `endpoint` of the alert says which.

## Impact

Every client waits for a token before its next call, so the whole product feels slow; above the timeout of the gateway the refresh fails and users are signed out.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of the platform is an Argo Rollout: name a pod
```

```sh
kubectl -n $NS top pods -l app.kubernetes.io/instance=$REL                           # CPU at the limit
kubectl -n $NS logs "${WEB_POD:?}" --since=15m | grep 'health probe failed' | tail    # names the dependency that fails
kubectl -n $NS logs "${WEB_POD:?}" --since=15m | grep -iE 'timed out|slow|pool' | tail
```

## Mitigation

- `user_service_db_pool_in_use_connections` at `user_service_db_pool_max_connections`: the pool is the limit. Look for a slow query on the database first; raise the pool only within the connection budget of [operations.md](../operations.md).
- `/api/signin` is slow as well: the password hashes use the CPU of the pods. Look at `UserServiceSigninFailures`, and let the autoscaler add pods or raise its limit.
- Only after a release: abort the rollout (`kubectl argo rollouts abort`).
- The database or Valkey itself is slow: hand over to the platform with the graphs of both.
