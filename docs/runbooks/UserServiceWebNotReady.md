# UserServiceWebNotReady

More than half of the web pods are not ready.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

The readiness probe (`/api/health`) fails on most web pods for 5 minutes. It checks the database (`SELECT 1` on the pool) and Valkey, so the cause is one of: the pooler or the database is down or saturated (the pool waits `DATABASE_ACQUIRE_TIMEOUT`, 2 seconds, and fails), Valkey (the rate limiter, the lockout counters and the cache) is down, or a rollout is stuck. A pod whose API listener is at `HTTP_MAX_CONNECTIONS` (`user_service_http_open_connections`) does not answer the probe either; it is not restarted (see [UserServiceConnectionsNearCap](UserServiceConnectionsNearCap.md)).

## Impact

The gateway drops not-ready pods from its endpoints: with no ready pod every request fails with a 5xx and the SLO alerts follow. A saturated pool and a down rate-limiter store both show up here; the service exports no metric of its own for them.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
```

```sh
kubectl -n $NS get pods -l app.kubernetes.io/component=web
kubectl -n $NS exec "${WEB_POD:?}" -- /app/service healthcheck
kubectl -n $NS port-forward "${WEB_POD:?}" 8080:8080 &
# --max-time must exceed HEALTH_PROBE_TIMEOUT (default 3s): raise it with that setting
for i in $(seq 10); do curl -s --max-time 5 localhost:8080/api/health && break; sleep 1; false; done ||
  { echo 'no answer from /api/health after 10 tries' >&2; false; }   # the answer names the failing dependency and its cause
kubectl -n $NS get clusters.postgresql.cnpg.io                   # the CloudNativePG cluster
kubectl -n $NS get pods -l cnpg.io/cluster                        # its instances
kubectl -n $NS get pods -l cnpg.io/poolerName                     # the pooler
psql "$DATABASE_URL" -c "select state, wait_event_type, count(*) from pg_stat_activity group by 1,2 order by 3 desc"
psql "$PGBOUNCER_ADMIN_URL" -c "show config"   # the console (database pgbouncer, an admin user): pool_mode, max_client_conn
valkey-cli -u "$VALKEY_URL" ping
valkey-cli -u "$VALKEY_URL" info clients | grep -E 'connected_clients|blocked_clients'   # needs an admin login; NOPERM is no fault
kubectl argo rollouts status ${FULL:?}-web -n $NS   # where rollout.enabled is false: kubectl -n $NS rollout status deploy/${FULL:?}-web
```

## Mitigation

- Kafka is never the cause: readiness does not ask it.
- Database down: fix the CloudNativePG cluster (`kubectl cnpg status <cluster>`); the pool reconnects by itself, no restart is needed.
- Pool exhausted (`pg_stat_activity` full of `active` or `idle in transaction` sessions, probe cause `timed out`): find the slow statement, cancel it with `select pg_cancel_backend(pid)`, and scale the pooler or lower the web replica count before raising `DATABASE_MAX_CONNECTIONS`.
- Valkey down: sign-in lockout and rate limiting fail closed or open as designed; restore Valkey (`kubectl -n <platform> get pods -l app.kubernetes.io/name=valkey`). Readiness returns when the ping succeeds.
- Stuck rollout: `kubectl argo rollouts abort ${FULL:?}-web -n $NS`, or `kubectl argo rollouts undo ${FULL:?}-web -n $NS` after a promotion (where `rollout.enabled` is false: `kubectl -n $NS rollout undo deploy/${FULL:?}-web`).
