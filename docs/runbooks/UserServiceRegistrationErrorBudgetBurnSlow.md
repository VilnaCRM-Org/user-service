# UserServiceRegistrationErrorBudgetBurnSlow

The registration error budget burns 6 times too fast.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

More than 3 % of the requests to `/api/users` ended in a 5xx over both the last 6 hours and the last 30 minutes. At this rate the 30-day budget of the 99.5 % SLO is gone in about 5 days.

## Impact

A fraction of the users fails; nothing is down. It opens a ticket and does not page, but it consumes budget the fast-burn alert would otherwise protect.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
```

Find which status the 5xx come from and whether one pod or one dependency is behind them:

```sh
kubectl -n $NS get pods -l app.kubernetes.io/component=web -o wide
kubectl -n $NS logs -l app.kubernetes.io/component=web --since=30m --tail=200 | grep -E '"level":"(ERROR|WARN)"'
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep 'user_service_endpoint_operations_total{endpoint="/api/users"'
curl -sS --max-time 5 localhost:9090/metrics | grep -E 'user_service_(outbox|mail)'
kubectl -n $NS get events --sort-by=.lastTimestamp | tail -20
```

A slow burn is usually one failing path rather than an outage: find the route's errors in the logs by `request_id` and the `http.route` field.

Check the readiness of the dependencies (`/api/health` names the failing one, see the health-probe runbook in `docs/operations.md`), then the database and Valkey:

```sh
kubectl -n $NS exec "${WEB_POD:?}" -- /app/service healthcheck
psql "$DATABASE_URL" -c "select state, count(*) from pg_stat_activity where datname = 'users' group by 1"
valkey-cli -u "$VALKEY_URL" ping
```

The fast-burn alert of the same flow is `UserServiceRegistrationErrorBudgetBurnFast`.

## Mitigation

- A bad release is the most common cause: check `kubectl argo rollouts get rollout ${FULL:?}-web -n $NS` (where `rollout.enabled` is false: `kubectl -n $NS rollout history deploy/${FULL:?}-web`), and abort or roll back the release.
- A dependency outage (database, Valkey): follow `UserServiceWebNotReady`.
- A traffic spike: scale the web Deployment (`kubectl -n $NS scale rollouts.argoproj.io/${FULL:?}-web --replicas=<n>` where no HPA owns it; `deploy/...` where `rollout.enabled` is false) or raise `autoscaling.maxReplicas`.
- Open a post-mortem when the fast burn lasted more than 15 minutes: the 30-day budget of 0.5 % is 3.6 hours of full outage.
