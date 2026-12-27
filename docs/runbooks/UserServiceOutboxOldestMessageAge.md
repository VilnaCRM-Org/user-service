# UserServiceOutboxOldestMessageAge

The oldest unpublished outbox message is too old.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_outbox_oldest_age_seconds` is above `observability.thresholds.outboxOldestAgeSeconds` (300 by default) for 5 minutes: the relay does not publish even the first row in line, so it is stopped, stuck on one message or cut off from the broker.

## Impact

Events are delayed by at least that age, and so are the mails that follow them (confirmation and password-reset mails queue behind the event). Users wait for a mail that does not arrive.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
OUTBOX=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-outbox -o name)   # by label: a long release name cuts the name
```

```sh
psql "$DATABASE_URL" -c "select position, id, topic, event_type, occurred_at, now() - occurred_at as age from outbox_messages where published_at is null order by position limit 5"
kubectl -n $NS logs "${OUTBOX:?}" -c outbox-relay --tail=200 | grep -iE 'error|warn|publish'
kubectl -n $NS exec "${OUTBOX:?}" -c outbox-relay -- /app/service healthcheck --worker
kubectl -n $NS get pods -l app.kubernetes.io/component=worker-outbox
```

## Mitigation

- The first row is the same for several minutes and the log names it: a message the broker rejects (too large, unknown topic). Fix the topic in `vilna-service.kafka` of `deploy/chart/values.yaml` and, in the same change, in `deploy/kafka/topics.yaml` (`make platform-activation` fails while they differ), and sync the Kafka Application of the service, then the relay resumes.
- Relay down or heartbeat stale: follow `UserServiceWorkerUnavailable`.
- Broker unreachable: follow `UserServiceOutboxPublishFailures`.
