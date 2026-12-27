# Deployed smoke suite

A small suite of [k6](https://k6.io) scripts that run against a deployed service (story 15.7). It never replaces a full suite (NFR-19).

| Script | Writes | Where it runs | What it proves |
| --- | --- | --- | --- |
| `read-only.js` | no | the `canary-smoke` analysis step of a production canary, and `make` by hand | liveness, readiness, the authentication gate |
| `load-smoke.js` | yes, its own account | the `k6-smoke` gate Job of a TEST deploy | `health`, `signin`, `getUser`, `refreshToken` and `oauth`: no failed request, p95 below 500 ms |
| `account-lifecycle.js` | yes, its own account | the `smoke` gate Job of a TEST deploy | the readiness check (database, Valkey, key files), register, confirm (token from the mail catcher), sign in, store and remove a picture (this needs the store of the avatars, with the driver `s3` the object store), reset the password (token from the mail catcher), sign in with the new one, delete |
| `public.js` | no | `make test-deployed-smoke` and `make test-deployed-smoke-prod-safe`, from outside the cluster and without an account | readiness, the refusals of the sign-in, refresh and OAuth token endpoints, p95 below 1 s (reads) and 1.5 s (refusals), measured from the internet |

`BASE_URL` is required by every script, `MAIL_CATCHER_URL` by `account-lifecycle.js` and `load-smoke.js`, and `OAUTH_CLIENT_ID` and `OAUTH_CLIENT_SECRET` by `load-smoke.js`. For `public.js`, `READ_ONLY=1` sends only the `GET` requests, and `ALLOW_HTTP=1` admits an address without TLS (a local service). A missing value, a failed check or a crossed threshold makes k6 exit with a non-zero status, which fails the Job.

`account.js` removes the account of a run on every path: it confirms an account that is still unconfirmed, then deletes it through its own token, and retries an answer of 429 or 5xx. When the deletion fails, the Job fails and prints the account. Two cases are left to the `reap` CronJob or an operator: an account that could not be confirmed because no mail arrived (removed after `UNCONFIRMED_ACCOUNT_TTL`), and a Job that its deadline killed.

`lanes.txt` lists the lanes of the gate and the test lanes of CI. `make check-gate-lanes` compares it with the chart and with the copy of these scripts and of the OpenAPI snapshot under `deploy/chart/files/` (a chart cannot read files outside its directory); `scripts/service/check-gate-lanes.py --sync` refreshes the copies.
