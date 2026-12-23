# UserServiceConsumerBacklogStale

The consumer backlog is not being measured.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_consumer_backlog_last_success_timestamp_seconds` of the event consumer is more than 10 minutes old, or still 0: no sample has read both the lag and the dead letters from the broker since then. `consume` samples every 15 seconds.

## Impact

`UserServiceConsumerLag` and `UserServiceDeadLetters` cannot be trusted: their gauges keep the last value they had, and 0 if they never had one. Events may be waiting unnoticed.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
kubectl -n $NS get pods -l app.kubernetes.io/component=worker-events
kubectl -n $NS logs deploy/$REL-user-service-worker-events -c consume --tail=200 | grep -iE 'backlog|kafka'
```

## Mitigation

- The log says which request failed (`backlog`). Check that the brokers answer and that the Kafka user may describe both consumer groups (`KAFKA_CONSUMER_GROUP` and `<group>.redrive`) and the events, retry and dead-letter topics.
- A topic that does not exist: create it (`deploy/kafka/topics.yaml`).
- No running pod: follow `UserServiceWorkerUnavailable`.
