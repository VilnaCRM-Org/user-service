# UserServiceStoreFallbackSlow

The database answers slowly in place of Valkey.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`.

## Meaning

The 95th percentile of `user_service_store_fallback_duration_seconds` was above 100 milliseconds for 5 minutes. It is observed for every use that was put to the database in place of Valkey, also one that failed.

## Impact

Requests are slower while Valkey is away. A use fails when it waits 1 second for a connection, when a statement takes 500 milliseconds, or when it waits 250 milliseconds for a row that another request holds ([UserServiceStoreFallbackFailed](UserServiceStoreFallbackFailed.md)).

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
```

```sh
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep -E 'valkey|store_fallback'
kubectl -n $NS logs "${WEB_POD:?}" --tail=500 | grep -iE 'valkey'
psql "$DATABASE_URL" -c "select state, wait_event_type, count(*) from pg_stat_activity where application_name = 'user-service-web-fallback' group by 1, 2"
psql "$DATABASE_URL" -c "select relname, n_live_tup, n_dead_tup, n_tup_hot_upd, last_autovacuum from pg_stat_user_tables where relname like 'fallback_%'"
```

## Mitigation

- Many dead rows and few HOT updates: a long transaction holds vacuum back. End it, then `VACUUM fallback_buckets`.
- Sessions that wait for `Lock`: many requests share one bucket, for example one client address. Look for a flood from one address, or a wrong `GATEWAY_TRUSTED_CIDRS` that makes all clients look like one.
- Restoring Valkey ends it ([UserServiceValkeyBreakerOpen](UserServiceValkeyBreakerOpen.md)).
