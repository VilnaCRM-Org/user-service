# UserServiceDeadLetters

Dead letters wait for an operator.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_dead_letter_messages` has been above 0 for 15 minutes: `user.events.v1.dlq` holds records that the redrive group (`<KAFKA_CONSUMER_GROUP>.redrive`) has not republished. A redrive commits what it republished, so the gauge falls to 0 once everything was redriven. A redriven record that fails again is parked again and counts again.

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
- A transient cause that is fixed: `service redrive --topic user.events.v1 --limit 50` (`docs/operations.md`, Workers). `processed_messages` makes a second delivery a no-op.
- A bug: ship the fix first, then redrive.
- A record that must never be applied: redrive is not selective; keep the record for the investigation until its retention ends, and note it in the incident.
