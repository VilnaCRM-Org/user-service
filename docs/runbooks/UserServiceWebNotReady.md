# UserServiceWebNotReady

More than half of the web pods are not ready.

Severity: critical. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

The readiness probe (`/api/health`) fails on most web pods for 5 minutes. It checks the database (`SELECT 1` on the pool) and Valkey, so the cause is one of: the pooler or the database is down or saturated (the pool waits `DATABASE_ACQUIRE_TIMEOUT`, 2 seconds, and fails), Valkey (the rate limiter, the lockout counters and the cache) is down, or a rollout is stuck.

## Impact

The gateway drops not-ready pods from its endpoints: with no ready pod every request fails with a 5xx and the SLO alerts follow. A saturated pool and a down rate-limiter store both show up here; the service exports no metric of its own for them.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
kubectl -n $NS get pods -l app.kubernetes.io/component=web
kubectl -n $NS exec deploy/$REL-user-service-web -- /app/service healthcheck
kubectl -n $NS port-forward deploy/$REL-user-service-web 8080:8080 &
curl -s localhost:8080/api/health        # names the failing dependency and its cause
kubectl -n $NS get cluster,pods -l cnpg.io/cluster              # CloudNativePG cluster and the pooler pods
psql "$DATABASE_URL" -c "select state, wait_event_type, count(*) from pg_stat_activity group by 1,2 order by 3 desc"
psql "$DATABASE_URL" -c "show pool_mode" -c "show max_client_conn"   # on the PgBouncer admin console
valkey-cli -u "$VALKEY_URL" ping
valkey-cli -u "$VALKEY_URL" info clients | grep -E 'connected_clients|blocked_clients'
kubectl -n $NS rollout status deploy/$REL-user-service-web
```

## Mitigation

- Database down: fix the CloudNativePG cluster (`kubectl cnpg status <cluster>`); the pool reconnects by itself, no restart is needed.
- Pool exhausted (`pg_stat_activity` full of `active` or `idle in transaction` sessions, probe cause `timed out`): find the slow statement, cancel it with `select pg_cancel_backend(pid)`, and scale the pooler or lower the web replica count before raising `DATABASE_MAX_CONNECTIONS`.
- Valkey down: sign-in lockout and rate limiting fail closed or open as designed; restore Valkey (`kubectl -n <platform> get pods -l app.kubernetes.io/name=valkey`). Readiness returns when the ping succeeds.
- Stuck rollout: `kubectl -n $NS rollout undo deploy/$REL-user-service-web` or abort the Argo Rollouts canary.
