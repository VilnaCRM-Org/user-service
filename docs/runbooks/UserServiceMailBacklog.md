# UserServiceMailBacklog

Mails wait to be sent.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_mail_delivery_backlog` is above `observability.thresholds.mailBacklog` (500 by default) for 15 minutes: rows of `mail_deliveries` with `status = 'pending'` pile up faster than the `mail-relay` container sends them over SMTP (port 587).

## Impact

Confirmation, password-reset and e-mail-change mails arrive late; users cannot finish those flows until they do.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
psql "$DATABASE_URL" -c "select status, count(*), min(created_at) from mail_deliveries group by 1"
psql "$DATABASE_URL" -c "select failure_reason, count(*) from mail_deliveries where status='pending' group by 1"
psql "$DATABASE_URL" -c "select id, subscriber, role, attempts, next_attempt_at, lease_until from mail_deliveries where status='pending' order by next_attempt_at limit 10"
kubectl -n $NS logs deploy/$REL-user-service-worker-outbox -c mail-relay --tail=200
kubectl -n $NS exec deploy/$REL-user-service-worker-outbox -c mail-relay -- /app/service healthcheck --worker
```

## Mitigation

- SMTP provider slow or rejecting (the log shows 4xx or 5xx replies, `rcpt_breaker`): check the provider status and the credentials (`SMTP_PASSWORD`, rotation in `docs/secrets.md`).
- Relay not running: follow `UserServiceWorkerUnavailable`.
- A burst: the relay drains it; raise `workers.outbox.mailResources` if the CPU is saturated.
- A NetworkPolicy that blocks SMTP 587 egress of the worker: check `kubectl -n $NS get networkpolicy`.
