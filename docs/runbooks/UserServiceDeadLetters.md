# UserServiceDeadLetters

Dead letters wait for an operator.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_dead_letter_messages` has been above 0 for 15 minutes: `user.events.v1.dlq` holds records that the redrive group (`<KAFKA_CONSUMER_GROUP>.redrive`) has not republished. A redrive commits what it republished, so the gauge falls to 0 once everything was redriven. A redriven record that fails again is parked again and counts again. If the gauge counts records that were redriven before, the broker dropped the offsets of the idle redrive group (`offsets.retention.minutes` below the retention of the topic, `docs/operations.md`): compare the event ids with the earlier redrive before you publish anything.

`user_service_consumer_backlog_last_success_timestamp_seconds` says when the worker last read the broker; an old value means this gauge is stale.

## Impact

The work of those events is not done. The broker drops a dead letter when the retention of the topic ends (30 days in `deploy/kafka/topics.yaml`), and it cannot be redriven after that.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
kubectl -n $NS exec deploy/$REL-user-service-worker-events -- /app/service redrive --topic user.events.v1 --limit 50 --dry-run
kubectl -n $NS logs deploy/$REL-user-service-worker-events -c consume --tail=200 | grep -i 'dead letter'
```

## Mitigation

- Find the cause in the error class of the listed messages and in the log.
- A transient cause that is fixed: redrive, as below.
- A bug: ship the fix first, then redrive.

```sh
kubectl -n $NS exec deploy/$REL-user-service-worker-events -- /app/service redrive --topic user.events.v1 --limit 50
```

- The command refuses with `holds no committed offset` on the first redrive of a cluster, or after the broker dropped the offsets. List the records with `--dry-run`, check in the logs and the incident notes that none of them was redriven before, then add `--from-oldest`.
- A second delivery of an event is a no-op only within `PROCESSED_MESSAGE_TTL_SECONDS` (7 days by default) of the first. A record that was handled longer ago runs its subscribers again, mails included.

## A record that must never be applied

`redrive` republishes in order and cannot skip one record. Note its partition and offset from the dry run.

1. Redrive the records in front of it: `--limit` set to their number.
2. Move the redrive group past it. No redrive may be running, so that the group is empty:

```sh
kafka-consumer-groups.sh --bootstrap-server <broker>:9092 --group "$KAFKA_CONSUMER_GROUP.redrive" \
  --topic user.events.v1.dlq:<partition> --reset-offsets --to-offset <offset + 1> --execute
```

The reset skips every earlier record of that partition that was not redriven, so do step 1 first. The record stays in the topic for the investigation until its retention ends. Where you have no broker access, silence the alert until then and record the reason in the incident; do not run a redrive that would take the record.
