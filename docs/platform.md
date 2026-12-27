# The service on the VilnaCRM platform

What the k3s platform of `VilnaCRM-Org/bootstrap-infrastructure` accepts, how the chart in `deploy/chart/` meets it, and what must exist before the first serve in the test cluster (epic E14, issue 573). The comparison was made on 2026-12-25 with bootstrap-infrastructure at commit `caf8b9e9f6796e8dcf684f681eb6f73360b67bdc` and with the pull requests [902](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/902) (Kafka, Valkey), [904](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/904) (flags), [905](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/905) (databases), [910](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/910) (tenants of the services) and [926](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/926) (suites after a deploy). Since then the chart moved to the library chart `vilna-service` 0.9.1, and the add-ons came to `main` (v0.83.0): Kafka and Valkey with 902, the databases with 905, the flags and observability with [924](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/924). Kafka, Valkey, the databases and the flags are switched off in test and prod.

## Contents

- [Stories of epic E14](#stories-of-epic-e14)
- [What the platform accepts and what the chart does](#what-the-platform-accepts-and-what-the-chart-does)
- [Prerequisites before the first serve](#prerequisites-before-the-first-serve)
- [What the platform still has to add](#what-the-platform-still-has-to-add)
- [Prepared files](#prepared-files)
- [Switching on Kafka](#switching-on-kafka)
- [Workflow callers](#workflow-callers)
- [Differences from the texts of the epic](#differences-from-the-texts-of-the-epic)
- [Order of the first deploy](#order-of-the-first-deploy)
- [Decisions for the owner](#decisions-for-the-owner)

## Stories of epic E14

"Rewrite" is the Rust rewrite (`specs/621-rust-rewrite/epics.md`, issue 621). S21.5 belongs to another epic, but its code is here.

| Story | State | What is left |
| --- | --- | --- |
| S14.1 Production image | done by the rewrite | nothing |
| S14.2 Idempotent consumers | done by the rewrite | accepted deviation: the story asks for a static check that fails on a consumer without a claim. There is none, because the claim in `processed_messages` stands before every handler and a handler cannot skip it |
| S14.3 Kafka and `user.events.v1` | done by the rewrite; the private authority of the brokers (`KAFKA_SSL_CA_FILE`) was missing and is added here | nothing |
| S14.4 Metrics, health, JSON logs | done by the rewrite | nothing; a log line has a `trace_id` only when the request brings `traceparent` |
| S14.5 SMTP, no AWS | done by the rewrite | nothing |
| S14.6 Feature flags | done by the rewrite; `make flags-lint` now checks the file of each environment by itself | nothing |
| S14.7 Chart, routes, CORS, workflows | done here; publishing waits for the owner to switch it on | [Workflow callers](#workflow-callers) |
| S14.8 Workers and migrations | done by the rewrite; fitted to the platform here | nothing |
| S14.9 Test suites on PostgreSQL 19 | done by the rewrite | nothing |
| S14.10 Sealed application keys | done: sealed Secrets, the check that a key file pair belongs together, the stop on a changed key, and a test that a second instance accepts the token of the first only with the same keys | the owner seals the keys |
| S14.11 Dump and import rehearsal | outdated (greenfield) | nothing |
| S14.12 Exposure ladder | runbook written: [exposure-ladder.md](exposure-ladder.md) | the rehearsal needs a running cluster and a caller that reads the flag |
| S14.13 Dark promotion, budgets, egress | done as far as code can: the soak runs weekly and fails above 80 % of the smaller memory limit of test and production; `publish.yml` publishes nothing without a green soak of the last 14 days and green checks of the commit. **Open:** an unsigned availability record stops a flag step above 5 %, but not a dark promotion to production (item 15 of [the list](#what-the-platform-still-has-to-add)) | the promotion, and the egress proof of the gate Jobs ([Egress](#egress)), need a running cluster |
| S14.14 Post-deploy gate | done as far as code can: the gate Jobs in the cluster, `make test-deployed-smoke` and `make test-deployed-schemathesis` against the public address, `GET /version.json`, and the caller as a [prepared file](#prepared-files) | the caller needs the reusable workflow of pull request 926 on `main`, and the owner applies the prepared change of a protected file |
| S14.15 Operability pack | done: alerts and runbooks for failed sign-ins, lockouts and slow token endpoints | three alerts wait for metrics of the platform ([Observability](#observability)) |
| S14.16 Valkey lost | done by the rewrite | nothing |
| S14.17 Redrive and dead letters | done by the rewrite; a test now proves that a redriven event is applied once | nothing |
| S14.18 Auth audit events | done by the rewrite | the 400-day archive is work of the platform; the password-reset lines have no source address |
| S21.5 Prepared statements behind PgBouncer | done for sqlx: `make integration-tests-pooler` runs the integration suite with PgBouncer in transaction mode; only the tests that need a session (`migrate`, a pool without a statement cache) connect directly. It proves named statements over several server connections, after the loss of a server connection and in a burst of 32 clients, and that the login opens no other database through the pooler | the same check against the real pooler of the platform |

## What the platform accepts and what the chart does

| Subject | Platform | Chart |
| --- | --- | --- |
| Library chart | a service builds on `vilna-service` from GHCR | the web Rollout is the one of the library; `vilna-service.digest` pins the archive, `make helm-test` downloads and compares it |
| Image | only `ghcr.io/vilnacrm-org/<service>` by digest | `vilna-service.image.digest`, set by Argo CD from `deploy/chart/release.yaml`; the zero digest of the values files only renders |
| Release record | `deploy/chart/release.yaml`, written by the release App only | the placeholder of a new service is committed |
| Names | release `user-service`, namespaces `user-service-test` and `user-service` | the same |
| Canary | Argo Rollouts; a Job that the Rollouts controller creates is refused | the canary is judged by Prometheus queries, not by a k6 Job. **This is weaker**: in test it proves that the new pods are ready, hold or are opening a database connection and reach Valkey, and calls no endpoint. The gate Jobs after the sync call them |
| Network policies | owned by the tenancy, chosen by the labels `vilna.io/egress-<class>` and `vilna.io/egress: external` | each role carries only the labels that it needs; the policies of the chart are off (`networkPolicy.enabled: false`) |
| Quota, size `small` | test: 500m CPU, 512Mi requested, 1Gi limit, 10 pods; prod: 1 CPU, 1Gi, 2Gi, 20 pods | the peak during a canary with one Job, in test 300m, 352Mi, 1024Mi (all of the limit quota) and 5 pods; in prod 525m, 768Mi, 1920Mi and 8 pods (`scripts/service/platform-chart-check.py`). The surge pod of a worker is not in these numbers: when it does not fit beside a canary, it waits for the canary to end |
| Priority | `vilna-test`; in prod `vilna-prod` and `vilna-batch` | the same |
| Commit of the running release | `https://<host>/version.json` with `Cache-Control: no-store` | `GET /version.json` answers `{"commit":"<40 hexadecimal digits>"}`, without a token and without any dependency; the image build sets it (`COMMIT_SHA`) |
| Metrics | scraped on ports 9090 and 9091 | ServiceMonitors for web and workers, no PodMonitor |
| Admission | the offline checker `platform_chart_admission.py` | no finding except `AD005` for the `SealedSecret` objects: the offline checker admits no such kind yet. The sealed values need it, so `platform-chart-check.py` accepts this one finding and no other |

`make helm-test` repeats the comparison: it renders both environments as Argo CD does and runs the admission checker of the pinned commit.

## Prerequisites before the first serve

Everything below is for the test cluster. Nothing of it exists today. The chart is written against these names; where the platform picks another one, change `values-test.yaml`.

### Tenant

| Item | Value |
| --- | --- |
| Tenant entry | `name: user-service`, `size: small`, `kafka: true`, `gateway: false`; the catalogue refuses `kafka: true` (TN001) until pull request 902 is switched on |
| Ingress | from the API gateway to port 8080 |
| Scrape ports | 9090 and 9091 |
| Egress classes | `databases`, `kafka`, `valkey`, `flags`, `external` and a new class `mail` for the mail catcher |
| Deploy switch | `deploy.test: true` in the tenant entry, so that the ApplicationSet creates `user-service-test`; the platform refuses it (TN016) until its admission policies enforce |
| Sealed Secrets | `user-service-test` in `additionalNamespaces` of the add-on and its Role and RoleBinding in `platform/rbac/sealed-secrets.yaml`; without them no `SealedSecret` here is ever unsealed |
| Offline checker | `SealedSecret` as an admitted kind (`AD005` today) |
| Observability | the namespace in the watched namespaces, the targets and the RBAC of the observability add-on |
| Admission | the image `docker.io/schemathesis/schemathesis@sha256:ddf8b3c9e0b3ee7edfa65dad4d0c0e05c53fb5d92f99db379d40da01883474c7` in the list of service images (the k6 image is admitted already) |

### Database

| Item | Value |
| --- | --- |
| Cluster | CloudNativePG `pg` in the namespace `databases`, which has this name in both environments, PostgreSQL 19 |
| Database and login | `users`, owned by the login `users` |
| Pooler | `pg-pooler.databases.svc:5432` with `sslmode=require`: this address goes into the sealed `DATABASE_URL`. PgBouncer 1.21 or later in transaction mode, `max_prepared_statements` 200 (at least 100), and `track_extra_parameters` with `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`: without it the service runs **without these limits and gets no error**, because CloudNativePG lets the pooler ignore unknown `options` ([operations.md](operations.md#pooler-parameters)) |
| Direct service | `pg-rw.databases.svc:5432` with `sslmode=require`, for the migrate Job only |
| Secret | `pg-role-users` with `username` and `password`, in `user-service-test` before the first sync, because the migrate Job runs before the objects of this chart. The owner seals one password three times: for the login, for this Secret and inside `DATABASE_URL`. The databases add-on writes the Secret; it needs the namespace, and Sealed Secrets in it, first |
| Connections | at most 52 clients at the pooler, when every role is replaced at once: web 2 x 8, relays 2 x (3 + 10), consumer 2 x 4, reaper 2; one more on the direct service for the migrate Job. In test the pooler accepts 400 clients and opens at most 25 server connections for the login `users`; the login may have 30 |

The names and sizes are those of the databases add-on, [bootstrap-infrastructure pull request 905](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/905), which is on `main` and switched off.

### Kafka

| Item | Value |
| --- | --- |
| Listener | `kafka.kafka-test.svc:9093`, SASL_SSL |
| Login | SCRAM-SHA-512, user `user-service` |
| Authority | ConfigMap `kafka-ca` with the key `ca.crt`. The tenancy creates it for every tenant with the class `kafka`, once the certificate is in `authorities.kafka` of `platform/tenancy/values.yaml` (pull request 902) |
| Topics, user and rights | the declaration `vilna-service.kafka` in `deploy/chart/values.yaml`, switched off ([Switching on Kafka](#switching-on-kafka)); the service creates no topic |

### Valkey

| Item | Value |
| --- | --- |
| Address in test | `valkey-0.valkey-test.svc.cluster.local:6379`, database 0, TLS only |
| Address in production | the Sentinels at `valkey-sentinel.valkey.svc.cluster.local:26379`, master `valkey`; the sealed `VALKEY_URL` then starts with `rediss+sentinel://` |
| Authority | ConfigMap `valkey-ca` with the key `ca.crt`, in the same way from `authorities.valkey`. The certificate of Valkey comes from a private authority, and without this ConfigMap no pod starts |
| Login | the ACL user `user-service`; the URL goes into the sealed `VALKEY_URL` |
| Keys | only `us:*` |
| Commands | `ping`, `get`, `set`, `getdel`, `del`, `pttl`, `exists`, `incr`, `pexpire`, `hmget`, `hset`, `eval`, `evalsha`, `script load`, `client setinfo`, `select` |
| Memory | about 100 MB. Pull request 902 gives the whole instance `maxmemory: 100mb`, so nothing is left for a second service |
| Eviction | must not evict keys that have a lifetime before they end, or a lockout ends early |

The user `user-service` of the service `valkey-acl` in `docker-compose.yml` has exactly these rights, and the integration tests run with it.

### Object storage, mail, flags and routes

| Item | Value |
| --- | --- |
| Object storage | the R2 bucket `user-service-avatars-test`, private, and a token that may read, write and delete objects in this bucket only |
| Mail catcher | `mailpit.mail-test.svc`, ports 1025 (SMTP) and 8025 (API), in a namespace of the class `mail`; the smoke test reads the confirmation and reset mails there |
| Mail relay | none in test; production uses `smtp-relay.brevo.com:587`, whose free plan sends 300 mails a day |
| Flag relay | `flags.flags.svc:1031` in both environments, which reads `deploy/flags/test.yaml` once items 9 and 10 of [the list](#what-the-platform-still-has-to-add) are done. The service itself evaluates no flag today: the callers do ([exposure-ladder.md](exposure-ladder.md)) |
| Routes | the entries of `deploy/routes/user-service.json` in the gateway, with the upstream `http://user-service-web.user-service-test.svc:8080` and the origin `https://app.vilnacrmtest.com` in place of the two placeholders of the file. `GET /version.json` is not in that file, because it is no operation of the API: the gateway needs one more anonymous route for it, never cached |
| Hosts | `api.vilnacrmtest.com` to the gateway, `app.vilnacrmtest.com` to the frontend, with certificates |
| Smoke client | an OAuth client for the last gate Job; see step 7 of [Order of the first deploy](#order-of-the-first-deploy) |

### Observability

The alerts below need metrics of kube-state-metrics with the plain labels `namespace` and `pod`. Pull request 910 brings all of them, for each namespace that `workloads` names (item 8 of [the list](#what-the-platform-still-has-to-add)). Until then these alerts never fire:

| Alert | Metrics |
| --- | --- |
| `UserServiceWebNotReady` | `kube_pod_owner`, `kube_pod_status_ready` |
| `UserServiceWorkerUnavailable` | `kube_deployment_status_replicas_available` |
| `UserServicePodRestarting` | `kube_pod_container_status_restarts_total` with the plain labels |

### Memory

The service needs 352Mi requested and 1024Mi of limits at its peak, which is the whole limit quota of the size `small`: any higher limit in test needs a larger tenant size; its share of Valkey is about 100 MB. The databases, Kafka and the mail catcher have budgets of their own.

### Egress

Each class of the network policies is proven by a request that cannot succeed without it. The proofs run after a deploy to test; nothing of this ran on a cluster yet.

| Class | Proof |
| --- | --- |
| `databases`, `valkey` | the readiness check `GET /api/health` answers 204 only when both answer; the gate Job `smoke` calls it first |
| `kafka` | at its start only: the outbox relay of `worker-outbox` passes its startup probe once the brokers have answered it. A change that restarts no relay pod, such as one of the network policy alone, is not proven by this. Readiness of the web pods does not ask Kafka ([operations](operations.md), "Kafka is not part of readiness") |
| `mail` | the gate Job `smoke` waits for the confirmation mail, which the mail relay hands to the catcher |
| `external` | the gate Job `smoke` uploads a picture and deletes it, both in the object storage |
| `flags` | none: the service sends no request to the relay today. The class is allowed for the day it reads its first flag |

## What the platform still has to add

This is the whole list, measured against the pull requests named above. What they bring already is not repeated.

| # | Open item | Where | Needed for |
| --- | --- | --- | --- |
| 1 | Switch on the add-ons `databases`, `kafka`, `valkey` and `flags` in test, and merge 910 | bootstrap-infrastructure | the first serve |
| 2 | Lift TN001 and create the second Application `user-service-test-kafka`, which installs `deploy/chart` into `kafka-test` with the release name `user-service` | after 902 | topics and rights |
| 3 | The certificate of the Kafka authority in `authorities.kafka` of `platform/tenancy/values.yaml` | after 902 | the start of a pod |
| 4 | The certificate of the Valkey authority in `authorities.valkey` of the same file | after 902 | the start of a pod |
| 5 | `kafka: true` and `deploy.test: true` in the tenant entry | tenancy | the first serve |
| 6 | The first reviewed commit in `BASELINES` and the mergers in `MERGERS` (file `_release_origin.py`) | release scripts | a release record |
| 7 | `user-service` in `SITES` (file `_site_probe.py`), with `api.vilnacrmtest.com` and `api.vilnacrm.com` | 926 | the suites after a deploy, the promotion |
| 8 | The metrics of the service: `user-service-test` in `workloads`, `watch`, `victoria-metrics-operator.watchNamespaces` and `targets` (ports 9090 and 9091), and `argo-rollouts-user-service` in `metrics.clients` (and with port 8090 in `targets`, for the metrics of the controller itself). `clients` replaces the list of the base values, so it repeats the entries that are there | the add-on `observability`, after 910 | the canary, whose analysis reads the metrics; the alerts |
| 9 | Access of a test namespace to the relay: `shared: true` in the class `flags`, in `platform/tenancy/values.yaml` and in `_networkpolicy.tpl` of the library chart, with a release of that chart | described in 904, not in its code | the callers of the flag |
| 10 | `deploy/flags/<env>.yaml` of this repository in `retriever.sources`, and a token for the relay that reads this repository too | the add-on `flags`, which came with 924; the token is made by the owner | the exposure ladder |
| 11 | The routes of `deploy/routes/user-service.json` and an anonymous, uncached `GET /version.json`, on the host `api` | api-gateway-service and the edge | public traffic, item 7 |
| 12 | A pass at Cloudflare for the runners of GitHub to the host `api`, which answered them with 403 on 2026-12-23 | the edge | the suites after a deploy |
| 13 | The commit status of the suites (`deploy` / `verify`): the permission "Commit statuses: write" of the release App, then the variable `DEPLOY_STATUS_ENABLED` | 926 and the owner | S14.14 |
| 14 | `user-service` in the variable `DEPLOYED_VERIFY_REQUIRED`, after a few green runs. Without it a red suite stops no promotion | 926 and the owner | S14.14, production |
| 15 | `promote.yml` and `service-rollback.yml` for `user-service`; both offer only `website` and `crm`. The promotion also refuses while the availability record of the service is not signed: nothing checks that today | release scripts | S14.13, production |
| 16 | More than 100 MB for Valkey before a second service uses it | 902 | the second service |
| 17 | An exception of the policy `vilna-tenancy-load-cronjobs` for the CronJob `user-service-reap` (its name, its schedule, `concurrencyPolicy: Forbid`, only in the two namespaces of the service). The policy also checks the image, arguments, account, volumes, variables and labels of a CronJob, so the exception covers these rules too. Today the policy refuses it, so **the first sync fails** | proposed in the text of 910, waits for the owner | the first serve |
| 18 | An archive of the audit log for 400 days | planned nowhere | S14.18 in production |
| 19 | The commit of v0.83.0 (`036cfaf8e260906fcd76efee54c4fb06645e1bb3`), which signs the images of this service, in `platform/signing/workflow-commits.txt`, and `user-service` with that commit in the values of `policy-controller` | bootstrap-infrastructure | before the signature policy is set to `enforce`; it is off today |

The bucket `user-service-avatars-test` with its token, the sealed values, the Environment `publish` and the OAuth client of the gate are steps of the owner ([Order of the first deploy](#order-of-the-first-deploy)).

## Prepared files

The folder `deploy/platform-activation/` holds what cannot be active yet. `make platform-activation` (part of `make service-checks`) fails when a file no longer fits the repository.

| File | Waits for | How to switch it on |
| --- | --- | --- |
| `deployed-verify.patch` | the reusable workflow of pull request 926 on `main` of bootstrap-infrastructure | replace both `<COMMIT>` by one full commit of its `main`, `git apply` the patch and delete it. It changes the protected file `scripts/check-invariants.sh`, so the pull request needs the label `approved-config-change`. Last, set the variable `DEPLOYED_VERIFY_ENABLED` to `true` |

The suites after a deploy hold no secret, so they cover readiness, the refusals of the sign-in and token endpoints, and the `GET` operations. Registration, mail and sign-in with a real account stay in the gate Jobs in the cluster, where the mail catcher is reachable.

## Switching on Kafka

Argo CD installs the chart a second time in the namespace of Kafka. There it renders only the declaration of the topics, the user and the rights, the sealed password and the Job that applies them; `deploy/chart/tests/kafka_test.yaml` proves that no other template renders there. The declaration is `vilna-service.kafka` in `deploy/chart/values.yaml`. It is off in every environment, because the Kafka of the platform does not run yet; while it is off, an installation in the namespace of Kafka fails.

For one environment, first `values-test.yaml` and later `values-prod.yaml`:

1. The platform runs Kafka in that environment (items 1 to 3 of [the list](#what-the-platform-still-has-to-add)).
2. The owner seals the password of the user `user-service` twice: for the namespace of Kafka as the Secret `kafka-user-user-service`, and for the namespace of the service as `KAFKA_SASL_PASSWORD` ([secrets.md](secrets.md#sealing-a-value)). In the first one the key is `user-service`. The password has 24 to 128 letters and digits, for example from `openssl rand -hex 32`: the Job refuses any other character, so a base64 value fails.
3. Set `vilna-service.kafka.sealedUsers.platform.user-service` to the first one and `vilna-service.kafka.enabled` to `true`, in one pull request: the library refuses the switch without the password.

`make platform-activation` fails when the declaration and the topics of the local broker (`deploy/kafka/topics.yaml`) differ, or when the values of an environment hold more of the declaration than these two keys.

## Workflow callers

Two workflows call the shared workflows of bootstrap-infrastructure, pinned to the commit of v0.83.0.

| File | What it does | When |
| --- | --- | --- |
| `.github/workflows/publish.yml` | builds the image, refuses a critical vulnerability, signs and pushes the image and the chart, then verifies the signature and starts the image | on a push to `main`, only when the variable `USER_SERVICE_PUBLISH_ENABLED` is `true`; it is not set today, so every job is skipped |
| `.github/workflows/service-ci.yml` | the check `release / Release shape`: only the release App may change `deploy/chart/release.yaml` | on every pull request, from the first one after this file is on `main` |

GitHub refuses `timeout-minutes` and `environment:` in a job that calls a workflow. The owner allowed one narrow exception for each rule: the workflow is on a list by file name, belongs to `VilnaCRM-Org/bootstrap-infrastructure` and is pinned by a full commit SHA, and the job has no steps. `make validate-invariants` lists `service-ci.yml` and `service-publish.yml` for the timeout; `make secret-isolation` lists only `service-publish.yml` for the Environment, wants every secret by name and keeps the condition on `main`. It also refuses every call, with or without a secret, that is neither in this repository nor on the list, and reads the parsed YAML for that. `tests/CLI/bats/called_workflows.bats` tests what stays refused.

A full SHA does not prove that a commit belongs to the organisation. Who approves a new pin checks that the commit is on `main` or a release tag of bootstrap-infrastructure.

`publish.yml` starts with `scripts/service/platform-readiness.py`, which refuses to publish while `values-test.yaml` holds a placeholder. `publish.yml` then refuses without a green run of `soak.yml` on `main` that is at most 14 days old and covers every scenario (`scripts/service/soak-check.py`), and waits in two jobs, 80 minutes at most, until every required check of the commit is green (`scripts/service/release-ci-check.py`, as `release-image.yml` does). `release-image.yml` publishes on tags today; when `publish.yml` is switched on, one of the two should go.

## Differences from the texts of the epic

- `promote.yml` and `service-rollback.yml` of bootstrap-infrastructure offer only `website` and `crm`. Pull request 910 adds this service to `release-pr.yml`, so a release can be recorded after it, but not promoted yet (item 15 of [the list](#what-the-platform-still-has-to-add)).
- The release check on `main` of bootstrap-infrastructure lets the version bot change only `CHANGELOG.md` and the version in `package.json`. The bot of this repository changes `CHANGELOG.md`, `Cargo.toml` and `Cargo.lock`, which only pull request 910 accepts: without it **the first version commit after the baseline blocks every later release**.
- The sealed values are in the values files, not in a folder of their own as in website, because the chart checks there that none is missing or in plain text.
- The outbox relay and the mail relay share one Deployment with two containers, as the rewrite decided. The consumer has its own.
- The canary is judged by metrics, because the admission policy refuses a k6 Job of the Rollouts controller. The k6 and Schemathesis Jobs run after the sync.
- The image is built for arm64 under emulation by the org workflow. A full Rust build may come near its limit of 60 minutes; this was not measured.

## Order of the first deploy

1. The platform provides the prerequisites above.
2. The owner seals the values and replaces `<account>` ([secrets.md](secrets.md#sealing-a-value)). `python3 scripts/service/platform-readiness.py --env test` must pass.
3. The owner creates the Environment `publish` (only `main`) with `COSIGN_PRIVATE_KEY` and `COSIGN_PASSWORD`, and only then sets the variable `USER_SERVICE_PUBLISH_ENABLED` to `true`: GitHub creates a missing Environment without protection.
4. The next merge to `main` publishes a digest. Then the owner, in this order: creates the rulesets for the App (its release branches, the branch of the production deploys and the production tags, as its document `service-release.md` lists them) and makes `release / Release shape` a required check of `main`, which guards `deploy/chart/release.yaml`; installs the App `vilna-release` on this repository; makes the two new packages, image and chart, public. The launch guide of pull request 910 has these steps (step 6).
5. The release App records it in `deploy/chart/release.yaml`, and Argo CD deploys it.
6. The migrate Job runs, the pods start and the gate Jobs run. The first start records the fingerprints of the keys. The Jobs `smoke` and `schemathesis` pass; `k6-smoke` **fails this once**, because its OAuth client cannot exist before the tables do.
7. A maintainer creates that client in the database of test and syncs again. The identifier has at most 32 characters (a UUID with dashes is too long). The identifier and the secret are the two values sealed under `sealedSecrets.smokeClient`; the table takes the SHA-256 of the secret in lower-case hexadecimal, never the secret:

   ```sql
   INSERT INTO oauth2_clients (identifier, name, secret, redirect_uris, grants, scopes, active, allow_plain_text_pkce)
   VALUES ('<client-id>', 'Smoke test', '<sha256-of-client-secret>', '[]', '["client_credentials"]', '["email"]', TRUE, FALSE);
   ```

## Decisions for the owner

| Decision | Recommendation |
| --- | --- |
| May the CronJob `user-service-reap` run (item 17)? | yes, exactly this one. It deletes expired rows every five minutes in one short process; the other way is a loop in one of the workers, which is new code in a pod that must do something else |
| Does a dark promotion to production need the signed availability record, as S14.13 says? | yes, checked by `promote.yml` (item 15): the service then runs in production, also without traffic. Until that check exists, do not promote |
| Is the free plan of the mail relay (300 mails a day) enough for production? | yes for the start; take a paid plan before the exposure passes 5 %, because a registration, a reset and every changed address send a mail |
| Which workflow publishes: `publish.yml` or `release-image.yml`? | `publish.yml`; remove `release-image.yml` after its first green run |
| May a red or old soak stop a release for up to a day? | yes: a run takes hours, but memory above its budget ends in restarts of the pods. The way out is a new green run, not a switch |
| Who may reach `api.vilnacrmtest.com`? | only requests that pass the access rules of the test environment, with an exception for `/version.json` and the runners of the suites; without the exception the suites cannot run |
| Is the prepared change of `scripts/check-invariants.sh` accepted? It adds two workflows of the organisation to the list of callable ones, and one job that may write issues | yes, together with pull request 926 |
