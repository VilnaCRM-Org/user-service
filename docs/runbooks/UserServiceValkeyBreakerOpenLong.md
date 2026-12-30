# UserServiceValkeyBreakerOpenLong

Valkey has not answered for 15 minutes.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`.

## Meaning

The same as [UserServiceValkeyBreakerOpen](UserServiceValkeyBreakerOpen.md), for 15 minutes: the outage does not end by itself.

## Impact

The same as there. It pages because the database is now the only store: when it fails too, every counted request and every sign-in is refused.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
```

```sh
kubectl -n $NS logs -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --prefix --tail=-1 --since=1h | grep 'valkey breaker'   # set WEB_POD to a pod whose last line says opened
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep -E 'valkey|store_fallback'
kubectl -n $NS logs "${WEB_POD:?}" --tail=500 | grep -iE 'valkey'
kubectl get pods -A -l app.kubernetes.io/name=valkey   # the add-on of the platform
valkey-cli -u "$VALKEY_URL" ping   # a Sentinel URL (prod): see "Asking Valkey by hand" in ../operations.md#valkey-lost
psql "$DATABASE_URL" -c "select state, wait_event_type, count(*) from pg_stat_activity where application_name = 'user-service-web-fallback' group by 1, 2"
psql "$DATABASE_URL" -c "select relname, n_live_tup, n_dead_tup, n_tup_hot_upd, last_autovacuum from pg_stat_user_tables where relname like 'fallback_%'"
```

## Mitigation

- Restore Valkey (platform on-call). Nothing has to be restarted here: each pod probes it every 5 seconds and logs `valkey breaker closed`. With a separate `VALKEY_LOCKOUT_URL`, that server is probed only by a sign-in or a second-factor check, so the gauge of a pod can stay 1 until it serves one.
- One pod only: with a separate `VALKEY_LOCKOUT_URL`, first check that server and let the pod serve a sign-in, which probes it. If the gauge stays 1 while both servers answer other pods, the fault is the network path or the node of the pod: delete the pod.
- After a rotation of the password or the authority: compare the sealed `VALKEY_URL` and the ConfigMap `valkey-ca` with the platform ([secrets](../secrets.md#rotating-a-secret)).
- Do not empty `fallback_buckets` or `fallback_entries`: that gives an attacker a new budget and lifts locks.
- Watch [UserServiceStoreFallbackSlow](UserServiceStoreFallbackSlow.md) and `UserServiceStoreFallbackFailed` while it lasts, and start no maintenance of the database.
