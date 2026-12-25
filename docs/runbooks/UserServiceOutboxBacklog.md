# UserServiceOutboxBacklog

The outbox holds a backlog of unpublished events.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_outbox_pending` is above the threshold (`observability.thresholds.outboxPending`, 1000 by default) for 10 minutes. The relay publishes the rows of `outbox_messages` with `published_at IS NULL` to Kafka.

## Impact

Events (user registered, confirmed, password changed) reach the other services and the mail relay late. No event is lost: the rows stay until published.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
OUTBOX=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-outbox -o name)   # by label: a long release name cuts the name
```

```sh
psql "$DATABASE_URL" -c "select count(*) as pending, min(occurred_at) as oldest, max(position) from outbox_messages where published_at is null"
psql "$DATABASE_URL" -c "select topic, count(*) from outbox_messages where published_at is null group by 1"
kubectl -n $NS get pods -l app.kubernetes.io/component=worker-outbox
kubectl -n $NS logs "${OUTBOX:?}" -c outbox-relay --tail=100
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep user_service_outbox
```

## Mitigation

- Relay down: follow `UserServiceWorkerUnavailable`.
- Broker refuses messages: follow `UserServiceOutboxPublishFailures`.
- A burst larger than the relay's rate (a bulk import, a loop): the backlog drains by itself; raise `workers.outbox.resources` or the relay batch size only if it does not clear within the hour.
- Never delete rows from `outbox_messages` by hand: the reaper removes the published ones after `OUTBOX_PUBLISHED_RETENTION_DAYS`.
