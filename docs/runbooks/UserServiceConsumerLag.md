# UserServiceConsumerLag

The event consumer lags behind its topics.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_consumer_lag` has been above `observability.thresholds.consumerLag` for 10 minutes: that many records of the events topic and of its retry topic are not committed by the consumer group. `consume` reads the offsets from the broker every 15 seconds; when the broker cannot answer, the gauge keeps its last value and the log says `a consumer backlog gauge keeps its last value`.

## Impact

The work of the subscribers (mail intents, account notifications, projections) is late. Nothing is lost while the records are within the retention of the topic (14 days).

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
kubectl -n $NS logs "${EVENTS:?}" -c consume --tail=200 | grep -iE 'error|poll|retry|dlq'
kafka-consumer-groups.sh --bootstrap-server "$BROKERS" --command-config client.properties --describe --group "${GROUP:?}"   # LAG per partition; the variables: UserServiceDeadLetters, "Kafka tools"
```

## Mitigation

- No pod or a restarting pod: follow `UserServiceWorkerUnavailable` or `UserServicePodRestarting`.
- A slow or unreachable dependency of a subscriber (database, object store): restore it; the consumer catches up.
- A sustained higher rate of events: raise `workers.events.replicaCount`, up to the number of partitions of the topic.
