# UserServiceStoreFallbackFailed

Neither Valkey nor the database answered.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`.

## Meaning

`user_service_store_fallback_total{outcome="failed"}` grew in the last 5 minutes, by `use`: `rate_limit`, `lockout`, `second_factor`, `social_state` or `resend`. The database gave no answer within 1 second for a connection, 500 milliseconds for a statement or 250 milliseconds for a row. For the lockouts and the social states this can happen while Valkey works, because each check asks both stores.

## Impact

The request was refused: 503 with `Retry-After`, or 500 for a second-factor code. Nothing is let through uncounted.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
```

The alert adds up all pods. Name the pod that logged the failure, which need not be the first one:

```sh
WEB_POD=$(kubectl -n $NS logs -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --prefix --tail=-1 --since=15m --max-log-requests=20 |
  grep 'the standby of valkey failed' | tail -n 1 | sed 's/^\[\(pod\/[^/]*\)\/.*/\1/')   # the prefix of the line is [pod/<name>/<container>]
echo "${WEB_POD:?no pod logged the failure}"
```

```sh
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep -E 'valkey|store_fallback'
kubectl -n $NS logs "${WEB_POD:?}" --tail=500 | grep -iE 'valkey'
psql "$DATABASE_URL" -c "select state, wait_event_type, count(*) from pg_stat_activity where application_name = 'user-service-web-fallback' group by 1, 2"
psql "$DATABASE_URL" -c "select relname, n_live_tup, n_dead_tup, n_tup_hot_upd, last_autovacuum from pg_stat_user_tables where relname like 'fallback_%'"
```

## Mitigation

- The log line `the standby of valkey failed` names the error. Database down: follow [UserServiceWebNotReady](UserServiceWebNotReady.md).
- `lock timeout` or `pool timed out` with a database that is well: too many requests for one row, or a session that holds it. Find it with `pg_blocking_pids` and end it.
- Restore Valkey as in [UserServiceValkeyBreakerOpen](UserServiceValkeyBreakerOpen.md) when it is away too.
