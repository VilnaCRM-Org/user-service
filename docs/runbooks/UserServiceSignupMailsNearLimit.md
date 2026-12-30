# UserServiceSignupMailsNearLimit

The sign-up mails of today are nearly used up.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`. Metrics: `user_service_signup_mails_today` and `user_service_signup_mail_daily_limit` ([metrics.md](../metrics.md)).

## Meaning

At least 80 percent of `SIGNUP_MAIL_DAILY_LIMIT` (default 200) is ordered since midnight UTC. A sign-up, each account of a batch, a sign-up with a passkey and a resend of the confirmation order one mail each, an address change takes three.

## Impact

None yet. At 100 percent nobody can sign up with a password or a passkey, or change an address, until midnight UTC ([UserServiceSignupMailsUsedUp](UserServiceSignupMailsUsedUp.md)). Password resets and security notices do not count and go on.

## Diagnosis

```sh
psql "$DATABASE_URL" -c "select day, ordered from signup_mail_days order by day desc limit 8"   # is today out of the ordinary?
psql "$DATABASE_URL" -c "select date_trunc('hour', created_at) as hour, count(*) filter (where confirmed) as confirmed, count(*) from users where created_at > now() - interval '1 day' group by 1 order by 1"
psql "$DATABASE_URL" -c "select status, count(*) from mail_deliveries where created_at > now() - interval '1 day' group by 1"
```

Many new accounts of which almost none is confirmed point at a script; a rise with the usual share of confirmed accounts is real demand. `user_service_rate_limit_rejections_total{limiter="signup_mail_ip"}` grows when single clients reach their own limit, and `limiter="email_change_user"` when accounts reach theirs.

## Mitigation

- Real demand: take a larger plan of the mail relay first, then raise `SIGNUP_MAIL_DAILY_LIMIT` in the values of the environment. Leave room for password resets and security notices.
- A script from a few addresses: lower `SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS`, or block the addresses at the edge.
