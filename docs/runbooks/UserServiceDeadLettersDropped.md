# UserServiceDeadLettersDropped

The consumer dropped records.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_consumer_messages_dropped_total` rose in the last hour: the broker refused the dead letter of a record, also without its value, and the consumer committed past it so that its partition goes on.

## Impact

The work of that event is not done and the record is in no dead-letter topic, so no redrive brings it back. It stays in the source topic only until the retention of that topic ends (14 days in `deploy/kafka/topics.yaml`).

## Diagnosis

The consumer logs each drop with the topic, partition and offset of the source record.

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
EVENTS=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-events -o name)
kubectl -n $NS logs "${EVENTS:?}" -c consume --since=2h | grep 'the broker refused the dead letter'
```

## Mitigation

- Read the record at the logged topic, partition and offset with the Kafka tools ([UserServiceDeadLetters](UserServiceDeadLetters.md#kafka-tools)) and keep a copy before the retention ends.
- Find why the broker refused it: the settings of `user.events.v1.dlq` (`max.message.bytes`, `cleanup.policy`) come first.
- Fix the cause, then apply the event again by hand or replay it from the outbox (`docs/operations.md`).
