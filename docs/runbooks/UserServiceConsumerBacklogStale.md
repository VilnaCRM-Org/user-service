# UserServiceConsumerBacklogStale

The consumer backlog is not being measured.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_consumer_backlog_last_success_timestamp_seconds` of the event consumer has been more than 10 minutes old, or still 0, for 5 minutes, so the alert fires about 15 minutes after the last read: no sample has read both the lag and the dead letters from the broker since then. `consume` samples every 15 seconds.

## Impact

`UserServiceConsumerLag` and `UserServiceDeadLetters` cannot be trusted: their gauges keep the last value they had, and 0 if they never had one. Events may be waiting unnoticed.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
EVENTS=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-events -o name)   # by label: a long release name cuts the name
```

```sh
kubectl -n $NS get pods -l app.kubernetes.io/component=worker-events
kubectl -n $NS logs "${EVENTS:?}" -c consume --tail=200 | grep -iE 'backlog|kafka'
```

## Mitigation

- The log says which request failed (`backlog`). Check that the brokers answer and that the Kafka user may describe both consumer groups (`KAFKA_CONSUMER_GROUP` and `<group>.redrive`) and the events, retry and dead-letter topics.
- A topic that does not exist: sync the Kafka Application of the service, whose Job makes the topics ([UserServiceOutboxPublishFailures](UserServiceOutboxPublishFailures.md)).
- No running pod: follow `UserServiceWorkerUnavailable`.
