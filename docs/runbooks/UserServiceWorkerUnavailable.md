# UserServiceWorkerUnavailable

A worker Deployment has no available pod.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`<release>-user-service-worker-outbox` (containers `outbox-relay` and `mail-relay`) or `<release>-user-service-worker-events` (container `consume`) has had no available pod for 5 minutes. The workers serve no HTTP port: the liveness probe is a heartbeat file that the loops touch, so a stuck loop is restarted and a failing start leaves the Deployment unavailable.

## Impact

Outbox: events are not published and mails are not sent (they queue in `outbox_messages` and `mail_deliveries`; nothing is lost). Events: the subscribers of the domain events do not run and the lag on the topic grows.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
OUTBOX=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-outbox -o name)   # by label: a long release name cuts the name
EVENTS=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-events -o name)   # by label: a long release name cuts the name
```

```sh
kubectl -n $NS get deploy,pods -l "app.kubernetes.io/instance=$REL,app.kubernetes.io/component in (worker-outbox,worker-events)"
kubectl -n $NS describe "${OUTBOX:?}" | sed -n '/Conditions/,/Events/p'
kubectl -n $NS logs "${OUTBOX:?}" -c outbox-relay --tail=100
kubectl -n $NS logs "${OUTBOX:?}" -c mail-relay --tail=100
kubectl -n $NS logs "${EVENTS:?}" -c consume --tail=100
kubectl -n $NS exec "${EVENTS:?}" -- /app/service healthcheck --worker
psql "$DATABASE_URL" -c "select count(*), min(occurred_at) from outbox_messages where published_at is null"
```

## Mitigation

- Pod `Pending` or `ImagePullBackOff`: a node, quota or registry problem; `kubectl describe pod`.
- `CrashLoopBackOff` with a configuration error (exit status 2): the log names the variable; fix the Secret or the ConfigMap and restart the worker (`kubectl -n $NS rollout restart "${OUTBOX:?}"` or `"${EVENTS:?}"`).
- `outbox-relay` never becomes ready: it beats only after the brokers have answered it once. Check `kubectl -n $NS logs "${OUTBOX:?}" -c outbox-relay` for `kafka call failed` with the `operation` `metadata` and its `reason`, then the Kafka settings, the sealed `KAFKA_SASL_PASSWORD` and the egress to the brokers.
- During a Kafka outage a restarted relay keeps the whole `worker-outbox` pod not ready, so this alert fires although `mail-relay` still sends. It clears after the brokers answer again.
- Heartbeat stale: a handler runs longer than `workers.heartbeatMaxAgeSeconds`; raise it above the longest handler (`docs/operations.md`, Workers).
- Broker or database unreachable: the worker exits with 1 and retries; restore the dependency (`UserServiceOutboxPublishFailures`).
- After the restart, watch `UserServiceOutboxBacklog` clear.
