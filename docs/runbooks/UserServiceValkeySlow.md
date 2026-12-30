# UserServiceValkeySlow

Valkey answers its commands slowly.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`.

## Meaning

The 95th percentile of `user_service_valkey_call_duration_seconds{stage="command"}` was above 100 milliseconds for 10 minutes. A command that ran into `VALKEY_COMMAND_TIMEOUT` is not in it; it counts as a failure.

## Impact

Every request waits for its rate limiters, so all of them are slower. When commands begin to time out the breaker opens and the database answers.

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
kubectl get pods -A -l app.kubernetes.io/name=valkey   # the add-on of the platform
valkey-cli -u "$VALKEY_URL" ping   # a Sentinel URL (prod): see "Asking Valkey by hand" in ../operations.md#valkey-lost
valkey-cli -u "$VALKEY_URL" info commandstats   # needs an admin login; NOPERM is no fault; in prod the primary with the options of that section and `info commandstats` in place of `ping`
```

## Mitigation

- A busy node or a slow disk under Valkey: hand over to the platform with the graph.
- Slow on one web pod only: its CPU is throttled or its node is busy.
- Another service that shares Valkey and runs slow commands: find it with `slowlog get`.
