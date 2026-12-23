# UserServiceEventSubscriberFailures

An event subscriber keeps failing.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_event_subscriber_failures_total{subscriber}` grew over the last 15 minutes: the consumer (`consume`) failed to handle messages for that subscriber. A transient error moves the message to `<topic>.retry`; after `CONSUMER_MAX_ATTEMPTS`, or at once for a permanent error, to `<topic>.dlq`.

## Impact

The work of that subscriber (a mail intent, a projection, a side effect of the event) is late or parked. Other subscribers are not affected. The alerts `UserServiceConsumerLag` and `UserServiceDeadLetters` watch the backlog this leaves behind.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
kubectl -n $NS logs deploy/$REL-user-service-worker-events -c consume --tail=200 | grep -iE 'subscriber|error|retry|dlq'
kubectl -n $NS exec deploy/$REL-user-service-worker-events -- /app/service redrive --topic user.events.v1 --limit 50 --dry-run
kafka-consumer-groups.sh --bootstrap-server <broker>:9092 --describe --group "$KAFKA_CONSUMER_GROUP"   # LAG per partition
kafka-console-consumer.sh --bootstrap-server <broker>:9092 --topic user.events.v1.dlq --from-beginning --max-messages 5 --property print.headers=true
psql "$DATABASE_URL" -c "select count(*) from processed_messages"
```

## Mitigation

- Find the cause in `x-error-class` and the scrubbed `x-error-message` of the dead letters (a database, SMTP or downstream outage, or a bug in the subscriber).
- A transient cause that is fixed: redrive the dead letters, first with `--dry-run`, then `kubectl -n $NS exec deploy/$REL-user-service-worker-events -- /app/service redrive --topic user.events.v1 --limit 50` (`docs/operations.md`, Workers; `UserServiceDeadLetters` explains `--from-oldest`). `processed_messages` makes a second delivery a no-op within `PROCESSED_MESSAGE_TTL_SECONDS` (7 days by default) only.
- A bug: roll back the release or ship the fix, then redrive.
- Lag growing with no failures: the consumer is slow or stopped; follow `UserServiceConsumerLag`.
