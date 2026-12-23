# UserServiceMailDeliveriesFailed

Failed mail deliveries wait for an operator.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_mail_deliveries_failed_unacknowledged` is above 0 for 15 minutes: rows of `mail_deliveries` ended in `status = 'failed'` (the dead letters) and nobody acknowledged them. `failure_reason` is `permanent_rejection`, `message_rejected`, `max_attempts`, `lease_expired` or `rcpt_breaker_exhausted`.

## Impact

The affected users never get their mail (a confirmation link, a password reset) and must ask again; a cluster of failures points at the provider or at a wrong sender setup.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
OUTBOX=$(kubectl -n $NS get deploy -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=worker-outbox -o name)   # by label: a long release name cuts the name
```

```sh
psql "$DATABASE_URL" -c "select failure_reason, count(*), min(settled_at), max(settled_at) from mail_deliveries where status='failed' group by 1"
psql "$DATABASE_URL" -c "select id, event_type, subscriber, role, attempts, failure_reason, settled_at from mail_deliveries where status='failed' order by settled_at desc limit 20"
kubectl -n $NS logs "${OUTBOX:?}" -c mail-relay --since=1h | grep -iE 'failed|rejected|breaker'
```

The payload is encrypted (`MAIL_PAYLOAD_ENCRYPTION_KEY`): do not try to read it in the database.

## Mitigation

- `permanent_rejection` for single recipients: bad addresses; nothing to fix; note them in the ticket.
- `message_rejected` or `rcpt_breaker_exhausted` in a cluster: the provider rejects the sender or the content; check the sender domain (SPF, DKIM) and the provider console, fix it, and ask the affected users to repeat the flow.
- `max_attempts` or `lease_expired`: the provider or the relay was unavailable for a long time; see `UserServiceMailBacklog`.
- The gauge counts `failed` rows that nobody acknowledged. The service has no acknowledge command yet (a follow-up of the mail relay); until it has, the alert stays while `failed` rows exist, so hand the case to the owner of the mail relay and silence the alert for the length of the investigation.
