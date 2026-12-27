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
kubectl -n $NS logs -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-events -c consume \
  --prefix --since=2h --tail=-1 | grep 'the broker refused the dead letter'
```

## Mitigation

- Read the record at the logged `source`, `partition` and `offset` before its retention ends and keep a copy, with the client configuration of [UserServiceDeadLetters](UserServiceDeadLetters.md#kafka-tools):

  ```sh
  kafka-console-consumer.sh --bootstrap-server "$BROKERS" --consumer.config client.properties \
    --topic <source> --partition <partition> --offset <offset> --max-messages 1 \
    --property print.headers=true --property print.key=true
  ```

- Find why the broker refused its dead letter: the settings of `user.events.v1.dlq` (`max.message.bytes`, `cleanup.policy`) come first. Fix that.
- Apply the event again. `service replay-outbox --from <time> --to <time>` publishes **every** published outbox row of that range again, not only this event: keep the range narrow. An event handled longer ago than `PROCESSED_MESSAGE_TTL_SECONDS` runs its subscribers again, mails included. Published rows are reaped after 14 days.
