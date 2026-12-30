# UserServiceSignupMailsUsedUp

Nobody can sign up with a password or a passkey until midnight UTC.

Severity: critical. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`. Metrics: `user_service_signup_mails_today` and `user_service_signup_mail_daily_limit` ([metrics.md](../metrics.md)).

## Meaning

The sign-up mails of the day are used up: `ordered` of today reached `SIGNUP_MAIL_DAILY_LIMIT`.

## Impact

A sign-up, a batch, a sign-up with a passkey, a resend of the confirmation and an address change answer `429` with the code `SIGNUP_DAILY_LIMIT_REACHED` and a `Retry-After` until midnight UTC, and store nothing. Signing in (a new account through a social provider included), password resets and security notices go on.

## Diagnosis

```sh
psql "$DATABASE_URL" -c "select day, ordered from signup_mail_days order by day desc limit 8"   # is today out of the ordinary?
psql "$DATABASE_URL" -c "select date_trunc('hour', created_at) as hour, count(*) filter (where confirmed) as confirmed, count(*) from users where created_at > now() - interval '1 day' group by 1 order by 1"
psql "$DATABASE_URL" -c "select status, count(*) from mail_deliveries where created_at > now() - interval '1 day' group by 1"
```

Many new accounts of which almost none is confirmed point at a script; a rise with the usual share of confirmed accounts is real demand. `user_service_rate_limit_rejections_total{limiter="signup_mail_ip"}` grows when single clients reach their own limit, and `limiter="email_change_user"` when accounts reach theirs.

## Mitigation

- Look first whether a script used up the day; then the limit did its work, and raising it only sends more mails to strangers. Block the addresses at the edge.
- Real demand: look at the mails the relay sent today, take a larger plan if needed, and raise `SIGNUP_MAIL_DAILY_LIMIT` in the values of the environment. The new value counts what today already ordered.
- Do not delete the row of today in `signup_mail_days`: the relay has sent these mails, and it refuses password resets too when its plan is used up.
