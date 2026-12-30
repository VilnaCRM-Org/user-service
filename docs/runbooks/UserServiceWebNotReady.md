# UserServiceWebNotReady

More than half of the web pods are not ready.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

The readiness probe (`/api/health`) fails on most web pods for 5 minutes. It checks the database (`SELECT 1` on the pool), the key files and Valkey or its standby in the database, so the cause is one of: the pooler or the database is down or saturated (the pool waits `DATABASE_ACQUIRE_TIMEOUT`, 2 seconds, and fails), the key files are missing, Valkey answers but does not return what the probe stored (the standby covers no wrong answer), or a rollout is stuck. A pod whose API listener is at `HTTP_MAX_CONNECTIONS` (`user_service_http_open_connections`) does not answer the probe either; it is not restarted (see [UserServiceConnectionsNearCap](UserServiceConnectionsNearCap.md)).

## Impact

The gateway drops not-ready pods from its endpoints: with no ready pod every request fails with a 5xx and the SLO alerts follow. A saturated pool shows up here. A loss of Valkey alone does not: see [UserServiceValkeyBreakerOpen](UserServiceValkeyBreakerOpen.md).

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
  { echo 'no answer from /api/health after 10 tries' >&2; false; }   # the answer names the failing dependency
kubectl -n $NS logs "${WEB_POD:?}" --tail=500 | grep 'health probe failed'   # the cause of the failure
kubectl -n $NS get clusters.postgresql.cnpg.io                   # the CloudNativePG cluster
kubectl -n $NS get pods -l cnpg.io/cluster                        # its instances
kubectl -n $NS get pods -l cnpg.io/poolerName                     # the pooler
psql "$DATABASE_URL" -c "select state, wait_event_type, count(*) from pg_stat_activity group by 1,2 order by 3 desc"
psql "$PGBOUNCER_ADMIN_URL" -c "show config"   # the console (database pgbouncer, an admin user): pool_mode, max_client_conn
valkey-cli -u "$VALKEY_URL" ping   # a Sentinel URL (prod): see "Asking Valkey by hand" in ../operations.md#valkey-lost
valkey-cli -u "$VALKEY_URL" info clients | grep -E 'connected_clients|blocked_clients'   # needs an admin login; NOPERM is no fault
kubectl argo rollouts status ${FULL:?}-web -n $NS   # where rollout.enabled is false: kubectl -n $NS rollout status deploy/${FULL:?}-web
```

## Mitigation

- Kafka is never the cause: readiness does not ask it.
- Database down: fix the CloudNativePG cluster (`kubectl cnpg status <cluster>`); the pool reconnects by itself, no restart is needed.
- Pool exhausted (`pg_stat_activity` full of `active` or `idle in transaction` sessions, probe cause `timed out`): find the slow statement, cancel it with `select pg_cancel_backend(pid)`, and scale the pooler or lower the web replica count before raising `DATABASE_MAX_CONNECTIONS`.
- Valkey down: it is never the only cause, because the database stands in for it. Look at the cause of `cache` in the log first. A timeout there can mean that a hanging Valkey used up most of the deadline (`HEALTH_PROBE_TIMEOUT`) and left too little for a slow answer of the database: compare `user_service_store_fallback_duration_seconds`. Otherwise fix the database first. For Valkey follow [UserServiceValkeyBreakerOpen](UserServiceValkeyBreakerOpen.md).
- The cause of `cache` in the log says that Valkey returned a different value or none: Valkey is the fault and not the database. Check that every pod writes to the primary and that Valkey is not evicting keys (`valkey-cli info memory`, `info replication`).
- Stuck rollout: `kubectl argo rollouts abort ${FULL:?}-web -n $NS`, or `kubectl argo rollouts undo ${FULL:?}-web -n $NS` after a promotion (where `rollout.enabled` is false: `kubectl -n $NS rollout undo deploy/${FULL:?}-web`).
