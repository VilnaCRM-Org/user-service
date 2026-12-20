# UserServiceOutboxPublishFailures

The broker does not take outbox messages.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_outbox_publish_failures_total` grew over the last 10 minutes, by `reason`: `broker`, the Kafka produce call failed or timed out (`KAFKA_DELIVERY_TIMEOUT_MS`); `lease_lost`, a relay published rows but could not mark them because the lease on them (`OUTBOX_LEASE_MS`) ran out and another relay claimed them, so they are published a second time (the consumers deduplicate on the event id).

## Impact

The failed rows stay in `outbox_messages` and are retried, so delivery is late, not lost; a long outage grows the backlog and the age (`UserServiceOutboxBacklog`, `UserServiceOutboxOldestMessageAge`).

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
kubectl -n $NS port-forward deploy/$REL-user-service-web 9090:9090 &
curl -s localhost:9090/metrics | grep user_service_outbox_publish_failures_total
kubectl -n $NS logs deploy/$REL-user-service-worker-outbox -c outbox-relay --tail=200 | grep -iE 'kafka|publish|sasl|timeout'
kubectl -n $NS get cm $REL-user-service -o yaml | grep KAFKA_
kubectl -n <kafka-namespace> get pods
kafka-topics.sh --bootstrap-server <broker>:9092 --describe --topic user.events.v1
```

## Mitigation

- Broker down or leaderless partition: restore Kafka (platform on-call); the relay retries by itself.
- `reason="lease_lost"`: a relay or the database was slower than `OUTBOX_LEASE_MS`. Find the slow step (broker latency near `KAFKA_DELIVERY_TIMEOUT_MS`, a paused pod, a slow database) and raise `OUTBOX_LEASE_MS` only if the step is legitimately slow; the value must stay above `KAFKA_DELIVERY_TIMEOUT_MS`.
- Authentication failure (`sasl`): the sealed secret `KAFKA_SASL_PASSWORD` changed or expired; rotate it as in `docs/secrets.md` and restart the worker.
- The topic is missing: apply `deploy/kafka/topics.yaml`.
- A NetworkPolicy change that cut the worker's egress to Kafka: check `kubectl -n $NS get networkpolicy`.
