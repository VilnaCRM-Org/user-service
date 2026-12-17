# UserServiceOutboxBacklog

The outbox holds a backlog of unpublished events.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_outbox_pending` is above the threshold (`observability.thresholds.outboxPending`, 1000 by default) for 10 minutes. The relay publishes the rows of `outbox_messages` with `published_at IS NULL` to Kafka.

## Impact

Events (user registered, confirmed, password changed) reach the other services and the mail relay late. No event is lost: the rows stay until published.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
psql "$DATABASE_URL" -c "select count(*) as pending, min(occurred_at) as oldest, max(position) from outbox_messages where published_at is null"
psql "$DATABASE_URL" -c "select topic, count(*) from outbox_messages where published_at is null group by 1"
kubectl -n $NS get pods -l app.kubernetes.io/component=worker-outbox
kubectl -n $NS logs deploy/$REL-user-service-worker-outbox -c outbox-relay --tail=100
kubectl -n $NS port-forward deploy/$REL-user-service-web 9090:9090 &
curl -s localhost:9090/metrics | grep user_service_outbox
```

## Mitigation

- Relay down: follow `UserServiceWorkerUnavailable`.
- Broker refuses messages: follow `UserServiceOutboxPublishFailures`.
- A burst larger than the relay's rate (a bulk import, a loop): the backlog drains by itself; raise `workers.outbox.resources` or the relay batch size only if it does not clear within the hour.
- Never delete rows from `outbox_messages` by hand: the reaper removes the published ones after `OUTBOX_PUBLISHED_RETENTION_DAYS`.
