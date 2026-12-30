# UserServiceValkeyBreakerOpen

Valkey does not answer, and the database stands in for it.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`.

## Meaning

`user_service_valkey_breaker_open` has been 1 on at least one web pod for 2 minutes: five calls in a row failed and every probe since then too. The log line `valkey breaker opened` names the reason (`timeout` or `error`), and `user_service_valkey_call_failures_total` the step.

## Impact

The database counts the rate limits and the lockouts and keeps the states of the social sign-in, so no request is refused for the outage, with one exception: a social sign-in that began before it fails, and the user has to start it again. Requests take a few milliseconds longer while the breaker is open; when Valkey hangs instead of refusing, the first calls and one probe every 5 seconds each wait for its timeouts first (up to 2.3 seconds in prod). Reads of the cache go to the database. A guesser gets at most one more budget for the window that is running, and a lock of Valkey that has no copy in the database does not hold until it is back. See [Valkey lost](../operations.md#valkey-lost).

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
```

## Mitigation

- Restore Valkey (platform on-call). Nothing has to be restarted here: each pod probes it every 5 seconds and logs `valkey breaker closed`. With a separate `VALKEY_LOCKOUT_URL`, that server is probed only by a sign-in or a second-factor check, so the gauge of a pod can stay 1 until it serves one.
- One pod only: with a separate `VALKEY_LOCKOUT_URL`, first check that server and let the pod serve a sign-in, which probes it. If the gauge stays 1 while both servers answer other pods, the fault is the network path or the node of the pod: delete the pod.
- After a rotation of the password or the authority: compare the sealed `VALKEY_URL` and the ConfigMap `valkey-ca` with the platform ([secrets](../secrets.md#rotating-a-secret)).
- Do not empty `fallback_buckets` or `fallback_entries`: that gives an attacker a new budget and lifts locks.
