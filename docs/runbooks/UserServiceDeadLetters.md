# UserServiceDeadLetters

Dead letters wait for an operator.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_dead_letter_messages` has been above 0 for 15 minutes: `user.events.v1.dlq` holds records that the redrive group (`<KAFKA_CONSUMER_GROUP>.redrive`) has not republished. The gauge counts the records the redrive group has not committed. A redrive commits what it republished and what it skipped for having no value (`x-payload-omitted`), so 0 does not say that every event was republished. A redriven record that fails again is parked again and counts again. A run stops at what the topic held when it began. If the gauge counts records that were redriven before, the broker dropped the offsets of the idle redrive group (`offsets.retention.minutes` below the retention of the topic, `docs/operations.md`): compare the event ids with the earlier redrive before you publish anything.

`user_service_consumer_backlog_last_success_timestamp_seconds` says when the worker last read the broker; an old value means this gauge is stale.

## Impact

The work of those events is not done. The broker drops a dead letter when the retention of the topic ends (30 days in `deploy/kafka/topics.yaml`), and it cannot be redriven after that.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
EVENTS=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-events -o name)   # by label: a long release name cuts the name
```

```sh
kubectl -n $NS exec "${EVENTS:?}" -- /app/service redrive --topic user.events.v1 --limit 50 --dry-run
kubectl -n $NS logs "${EVENTS:?}" -c consume --tail=200 | grep -i 'dead letter'
```

## Mitigation

- Find the cause in the error class of the listed messages and in the log.
- A transient cause that is fixed: redrive, as below.
- A bug: ship the fix first, then redrive.
- A record that must never be applied: do not run the command below; follow the section at the end.
- Before a rollback to a release whose redrive does not know `x-payload-omitted`, redrive what waits with the current one, until a dry run lists nothing (records that must never be applied: see the section at the end): the older command would publish such a record with an empty value and commit it.
- A record with the header `x-payload-omitted` has no value left: a redrive commits past it without publishing it. The dry run shows it as `payload_omitted=<bytes> source=<topic>[<partition>]@<offset>`; read the original there while the retention of that topic lasts (14 days for `user.events.v1` and its retry topic).

```sh
kubectl -n $NS exec "${EVENTS:?}" -- /app/service redrive --topic user.events.v1 --limit 50
```

- The command refuses with `holds no committed offset` on the first redrive of a cluster, or after the broker dropped the offsets. List the records with `--dry-run`, check in the logs and the incident notes that none of them was redriven before, then add `--from-oldest`.
- A redrive that was interrupted or killed holds its partitions until its session ends, about 45 seconds; a run started meanwhile reports that it got no partition. It does not publish again what the stopped run had committed.
- A second delivery of an event is a no-op only within `PROCESSED_MESSAGE_TTL_SECONDS` (7 days by default) of the first. A record that was handled longer ago runs its subscribers again, mails included.

## Kafka tools

The service image holds no Kafka tools and no shell. Run `kafka-consumer-groups.sh` from a host or pod that has them and reaches the brokers. Production listens with SASL_SSL on port 9093, so every command needs a client configuration:

```sh
GROUP=$(kubectl -n $NS get configmap "${FULL:?}" -o jsonpath='{.data.KAFKA_CONSUMER_GROUP}') \
  && GROUP=${GROUP:-user-service} || unset GROUP      # user-service is the default, when the chart sets none
BROKERS=kafka.kafka.svc:9093       # config.KAFKA_BOOTSTRAP_SERVERS of the release
umask 077
cat > client.properties <<'PROPERTIES'
security.protocol=SASL_SSL
sasl.mechanism=SCRAM-SHA-512
sasl.jaas.config=org.apache.kafka.common.security.scram.ScramLoginModule required username="user-service" password="<KAFKA_SASL_PASSWORD>";
PROPERTIES
```

Add `ssl.truststore.location` when the brokers use a private certificate authority, and delete `client.properties` afterwards.

## The group lost its offsets

A dry run that ends with `holds no committed offset` means that a redrive starts at the oldest record of every partition. `redrive` refuses that only while the group holds no offset for any partition: one committed or reset partition switches the refusal off, and the others start at their oldest record without a warning. So before any other step, set **every** partition of the dead-letter topic, while no redrive runs:

```sh
# For each partition, 0 to 2 (deploy/kafka/topics.yaml). Nothing of it was redriven before:
kafka-consumer-groups.sh --bootstrap-server "$BROKERS" --command-config client.properties --group "${GROUP:?}.redrive" \
  --topic user.events.v1.dlq:<partition> --reset-offsets --to-earliest --execute
# Records below <first offset not yet redriven> were redriven before:
kafka-consumer-groups.sh --bootstrap-server "$BROKERS" --command-config client.properties --group "${GROUP:?}.redrive" \
  --topic user.events.v1.dlq:<partition> --reset-offsets --to-offset <first offset not yet redriven> --execute
```

## A record that must never be applied

`redrive` cannot skip a record. It reads each partition in order, but it mixes the partitions in no fixed order, and the partition it starts with changes from run to run. What holds is this: a run with `--limit N` takes at most N records of any one partition, its first N waiting ones. So a limit no higher than the number of records in front of the forbidden one **in its own partition** cannot reach it, whatever the other partitions hold and whatever arrives meanwhile.

Make sure that no other redrive runs. If the group lost its offsets, do the section above first.

1. List everything that waits (if the list holds as many messages as the limit, raise the limit):

   ```sh
   kubectl -n $NS exec "${EVENTS:?}" -- /app/service redrive --topic user.events.v1 --limit 1000 --dry-run
   ```

2. Note the partition P and the offset O of the forbidden record. Count N: the lines of `user.events.v1.dlq[P]` with an offset below O. Lines of other partitions do not count. With more than one forbidden record, take the smallest N of them.
3. If N is above 0, redrive at most N, right after the dry run, and go back to step 1. Part of the limit may go to other partitions, so it can take several rounds:

   ```sh
   kubectl -n $NS exec "${EVENTS:?}" -- /app/service redrive --topic user.events.v1 --limit <N>
   ```

4. If N is 0, move the group past the record:

   ```sh
   kafka-consumer-groups.sh --bootstrap-server "$BROKERS" --command-config client.properties --group "${GROUP:?}.redrive" \
     --topic user.events.v1.dlq:<P> --reset-offsets --to-offset <O + 1> --execute
   ```

5. Run the dry run again: the record is no longer listed. If another forbidden record is still listed, go back to step 1. Only when none is left, redrive the rest as usual.

The record stays in the topic for the investigation until its retention ends. Where you have no broker access, do steps 1 to 3, then silence the alert, record the reason in the incident and run no further redrive.
