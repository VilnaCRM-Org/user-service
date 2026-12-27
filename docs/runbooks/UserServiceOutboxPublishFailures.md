# UserServiceOutboxPublishFailures

The broker does not take outbox messages.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_outbox_publish_failures_total` grew over the last 10 minutes, by `reason`: `broker`, the Kafka produce call failed or timed out (`KAFKA_DELIVERY_TIMEOUT_MS`); `lease_lost`, a relay published rows but could not mark them because the lease on them (`OUTBOX_LEASE_MS`) ran out and another relay claimed them, so they are published a second time (the consumers deduplicate on the event id); `rejected`, the broker refused one record for good (a message too large, a bad topic): the relay skips that row, counts one attempt on it (`SELECT position, attempts, record_key FROM outbox_messages WHERE published_at IS NULL AND attempts > 0 ORDER BY attempts DESC`) and goes on with the other keys, while the later rows of the same `record_key` wait behind it to keep their order; the row is tried again on every round and is never dropped or parked, so fix the cause or remove the row by hand; `settle_failed`, the statement that marks the published rows failed twice, so they stay claimed until the lease runs out and are published a second time.

An unreachable broker shows here as `reason="broker"`. It does not make a web pod unready (ADR 0006), so these alerts are how it is noticed. They need a row to publish: while the outbox is idle, an unreachable broker raises none of them.

## Impact

The API keeps serving. The failed rows stay in `outbox_messages` and are retried, so delivery is late, not lost; a long outage grows the backlog and the age (`UserServiceOutboxBacklog`, `UserServiceOutboxOldestMessageAge`).

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
OUTBOX=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-outbox -o name)   # by label: a long release name cuts the name
```

```sh
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep user_service_outbox_publish_failures_total
kubectl -n $NS logs "${OUTBOX:?}" -c outbox-relay --tail=200 | grep -iE 'kafka|publish|sasl|timeout'
kubectl -n $NS get cm ${FULL:?} -o yaml | grep KAFKA_
kubectl -n <kafka-namespace> get pods
kafka-topics.sh --bootstrap-server <broker>:9092 --describe --topic user.events.v1
```

## Mitigation

- Broker down or leaderless partition: restore Kafka (platform on-call); the relay retries by itself.
- `reason="lease_lost"`: a relay or the database was slower than `OUTBOX_LEASE_MS`. Find the slow step (broker latency near `KAFKA_DELIVERY_TIMEOUT_MS`, a paused pod, a slow database) and raise `OUTBOX_LEASE_MS` only if the step is legitimately slow; the value must stay above `KAFKA_DELIVERY_TIMEOUT_MS`.
- Authentication failure (`sasl`): the password in `KAFKA_SASL_PASSWORD` and the one of the user `user-service` at the brokers differ. Both come from one value that is sealed twice ([Switching on Kafka](../platform.md#switching-on-kafka)). Seal a new one for both and wait until the Kafka Application of the service is Synced and its Job has completed. The Job says nothing about the Secret of the worker: check that `Secret` and the age of the pods as in step 3 of [Rotating a secret](../secrets.md#rotating-a-secret), and only then restart the worker, if its pods are older. A restart alone changes nothing at the brokers.
- A relay that was started or restarted while the broker does not answer is not ready and restarts until it does (`docs/operations.md`, "Kafka is not part of readiness"). Because of the container restart back-off it may take a few minutes to resume after the broker is back. While the broker is away, requests keep adding rows to `outbox_messages` and only published rows are reaped: in a long outage, watch the free disk of the database. On a new release with `reason="broker"` from the start, suspect the Kafka settings.
- The topic is missing: sync the Kafka Application of the service (`user-service-test-kafka` in test), whose Job makes the topics and the rights, and read the log of the Job when it fails. `deploy/kafka/topics.yaml` is for the local broker only.
- A NetworkPolicy change that cut the worker's egress to Kafka: check `kubectl -n $NS get networkpolicy`.
