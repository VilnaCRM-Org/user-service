# Deployed smoke suite

A small suite of [k6](https://k6.io) scripts that run against a deployed service (story 15.7). It never replaces a full suite (NFR-19).

| Script | Writes | Where it runs | What it proves |
| --- | --- | --- | --- |
| `read-only.js` | no | the `canary-smoke` analysis step of a production canary, and `make` by hand | liveness, readiness, the authentication gate |
| `load-smoke.js` | no | the `k6-smoke` gate Job of a TEST deploy | the same read-only operations under 3 virtual users, p95 below 500 ms |
| `account-lifecycle.js` | yes, its own account | the `smoke` gate Job of a TEST deploy | register, confirm (token from the mail catcher), sign in, delete |

`BASE_URL` is required by every script and `MAIL_CATCHER_URL` by `account-lifecycle.js`. A failed check or threshold makes k6 exit with status 99, which fails the Job.

`lanes.txt` lists the lanes of the gate. `make check-gate-lanes` compares it with the chart and with the copy of these scripts and of the OpenAPI snapshot under `deploy/helm/user-service/files/` (a chart cannot read files outside its directory); `scripts/service/check-gate-lanes.py --sync` refreshes the copies.
