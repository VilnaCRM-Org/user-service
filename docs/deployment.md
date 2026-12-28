# Deployment

The template ships the deploy contract of the VilnaCRM k3s platform: a thin Helm chart over the library chart `vilna-service`, and workflows that call the organisation's reusable workflows. The platform (bootstrap-infrastructure) owns the cluster, the database, Kafka, the edge and the promotion.

## Files

| Path | Content |
| --- | --- |
| `deploy/chart` | the chart: identity (`Chart.yaml`), values, schema, tests and the release record `release.yaml` |
| `deploy/chart/templates` | one include of the library and the named extras (migration Job, workers, post-sync gate) |
| `deploy/routes/service.json` | the public routes, for the API gateway |
| `deploy/flags` | feature flag files for test and prod |
| `deploy/kafka/topics.yaml` | the topics the service needs, see [Kafka of the platform](#kafka-of-the-platform) |
| `deploy/Tiltfile` | the chart on a local cluster, see [Local cluster](#local-cluster) |
| `deploy/verify/layers.txt` | the layers of the delivery contract that are checked (only `1` exists; [operations](operations.md#what-differs-from-the-delivery-contract-stories)) |

## Who owns what

The template owns the templates, the schema, the Tiltfile, the workflows and the check scripts; the template sync updates them. A service owns everything the sync ignores: `Chart.yaml`, `Chart.lock`, `vilna-service.digest`, the values files, the chart tests, `release.yaml`, the routes, the flags and the topics. See the sync guides for a service that predates `deploy/`.

## Rename the chart

The publish workflow refuses a chart whose name is not the repository name, and `make validate-chart` checks it, so a new repository must rename the chart first. From the repository root, with the lower-case repository name in `NAME`:

```sh
NAME=my-service
grep -rl rust-service-template deploy | xargs sed -i.bak "s/rust-service-template/${NAME}/g"
find deploy -name '*.bak' -delete
make validate-chart
```

**Push the rename directly to `main`, as the first push of the new repository, before you add rulesets and before any pull request.** The shape check of `service-ci.yml` accepts the placeholder `release.yaml` only as a new file, so a pull request that renames the service inside it fails.

For a name that ends in `-service`, also drop that ending from the topic names (`KAFKA_EVENTS_TOPIC` and `deploy/kafka/topics.yaml`): `my.events.v1`, see [Kafka of the platform](#kafka-of-the-platform).

Then replace the placeholder hosts (`*.invalid`) in `values-test.yaml` and `values-prod.yaml`, and set `vilna.io/owner` and `vilna.io/cost-center` in `values.yaml`. `make validate-chart` takes the repository name from `SERVICE_REPOSITORY`, then `GITHUB_REPOSITORY`, then the remote `origin`.

## The workload

| Setting | Value |
| --- | --- |
| Ports | 8080 API (`APP_PORT`), 9090 metrics only (`MANAGEMENT_PORT`); 8081 is reserved by the platform |
| Probes | startup and liveness `/ping`, readiness `/api/health` |
| Shutdown | `preStop` 10 s, then `SHUTDOWN_GRACE_PERIOD` (at most `drainSeconds`, 20 s); grace period 45 s |
| Settings | `vilna-service.config`, public, in a ConfigMap |
| Secrets | the Secret `<name>-env`, created outside the chart (never rendered). It holds `DATABASE_URL` and, when used, the Kafka credentials |
| Priority | `vilna-test` in test, `vilna-prod` in prod |
| Hardening | non-root, read-only root file system, no capabilities, `RuntimeDefault` seccomp, no service account token |

With `APP_ENV: prod` the service accepts brokers only over TLS (`KAFKA_SECURITY_PROTOCOL` `ssl` or `sasl_ssl`). Set `OUTBOX_ENABLED` to `true` only together with `workers.outboxRelay.enabled`: nothing else publishes the stored events. For a broker with a private authority, put its certificate (public, never a key) into `vilna-service.config`, for example as `KAFKA_CA_PEM`, mount it with `vilna-service.configFiles` at `/srv/kafka/ca.crt` and set `KAFKA_TLS_CA_FILE` to that path: the library mounts it into the app, the chart into the workers.

Only the paths of `httpRoute.rules` are public. Keep the metrics path, the probes and the API documentation out of them. Add `kafka` or `flags` to `vilna-service.egress.classes` when you set `KAFKA_BOOTSTRAP_SERVERS` or `FEATURE_FLAGS_OFREP_URL`, and keep the tenant's catalog entry in step.

## Local cluster

`tilt up -f deploy/Tiltfile` builds the production image, runs the migration Job and then the service, on 8080 and 9090. It needs Tilt, Helm, Docker and a local cluster with the Argo Rollouts controller, the PriorityClass `vilna-test`, a PostgreSQL database and the Secret `<name>-env` with its `DATABASE_URL`. Tilt refuses a cluster that does not look local.

The local platform of bootstrap-infrastructure (its targets `stack-up` and `stack-tilt`) builds and deploys a service itself, through Argo CD, once `local/services.yaml` and the tenancy catalog there list it. It creates only Secrets named `<database>-login`, and its project admits no migration Job, so create `<name>-env` and run the migration by hand there. It also includes `deploy/Tiltfile`, which then does nothing.

## Kafka of the platform

Kafka is still off in test and prod. This section follows [pull request 902](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/902) of bootstrap-infrastructure, which is not merged yet; its docs/kafka.md wins when they differ. Do nothing of this before the platform turns Kafka on.

| Subject | Rule |
| --- | --- |
| Brokers | `KAFKA_BOOTSTRAP_SERVERS` is `kafka.kafka-test.svc:9093` in test and `kafka.kafka.svc:9093` in prod |
| Login | `KAFKA_SECURITY_PROTOCOL: sasl_ssl` and `KAFKA_SASL_MECHANISM: SCRAM-SHA-512`; the user (`KAFKA_SASL_USERNAME`) is the service name; the password (`KAFKA_SASL_PASSWORD`) comes from the Secret `<name>-env`. It must be the password that is sealed in `sealedUsers.platform`, 24 to 128 letters and digits |
| Certificate | the authority of the platform, as the ConfigMap `kafka-ca` in the namespace. The library cannot mount that ConfigMap, so copy the certificate into `KAFKA_CA_PEM` as described above |
| Topic names | `<context>.<stream>.v<major>`, then `.retry` or `.dlq`. The context is the service name without `-service`: `user-service` owns `user.events.v1`, not `user-service.events.v1`. Change `KAFKA_EVENTS_TOPIC` and the topics together |
| Consumer group | begins with the service name; `redrive` uses `<group>.redrive`, which the same rule covers |
| Ownership | an entry of the service in `platform/addons/kafka/files/grants.yaml` of bootstrap-infrastructure, by a pull request there. The topic of another service also needs a grant there |

From version 0.9.0 of the library chart, `vilna-service.kafka` declares the topics, users and rights, and a Job of the platform applies them. The values that replace `deploy/kafka/topics.yaml` are then:

```yaml
vilna-service:
  egress:
    classes: [databases, kafka]
  kafka:
    enabled: true
    topics:
      - {name: rust-service-template.events.v1, partitions: 3, config: {retention.ms: '1209600000'}}
      - {name: rust-service-template.events.v1.retry, partitions: 3, config: {retention.ms: '1209600000'}}
      - {name: rust-service-template.events.v1.dlq, partitions: 3, config: {retention.ms: '2592000000'}}
    users:
      - {name: rust-service-template, producerByteRate: 10485760, consumerByteRate: 10485760}
    acls:
      - {user: rust-service-template, type: topic, name: rust-service-template., pattern: prefixed, operations: [Read, Write, Describe]}
      - {user: rust-service-template, type: group, name: rust-service-template, pattern: prefixed, operations: [Read]}
    sealedUsers:
      platform: {rust-service-template: <output of kubeseal>}
```

These two rights are all that `serve`, `outbox-relay`, `consume` and `redrive` need. The brokers end a session after one hour; the client logs in again by itself.

The template uses no Valkey. A service that needs it reads docs/valkey.md of the same pull request first: only TLS, a private authority (ConfigMap `valkey-ca`), an own key prefix, and an expiry on every key.

## Platform prerequisites

What the platform must provide before the first serve (tenant entry with its `deploy.<env>` switch, database, Kafka, secrets, observability, quota) is worked through for a real service in the platform document of user-service (platform.md in its documentation), on [pull request 627](https://github.com/VilnaCRM-Org/user-service/pull/627), which is not merged yet.

## Publish

A push to `main` runs `.github/workflows/publish.yml`, which calls `service-publish.yml` of bootstrap-infrastructure: it builds both architectures, signs, and pushes the image and the chart by digest. It runs no smoke test. The image version, shown by the metrics and the image label, is the commit, because the workflow knows no release version when it builds.

The job `smoke` checks the signature against `SIGNER_REF`, the pinned commit of `service-publish.yml`. A Dependabot pull request that bumps that pin must change `SIGNER_REF` in `publish.yml` too, or `make validate-delivery-contract` fails.

The test that blocks a broken image is `multi-arch.yml` on the pull request, on both architectures. The job `smoke` of `publish.yml` runs after the signing, on amd64 only, and does not stop a release by itself: a failure turns the run red, and a person must act.

Publishing is off until a service turns it on. The template itself never publishes. A service needs:

1. the renamed chart on `main` ([Rename the chart](#rename-the-chart));
2. the repository variable `SERVICE_PUBLISH_ENABLED` set to `true`;
3. the environment `publish`, admitting only `main`, with the secrets `COSIGN_PRIVATE_KEY` and `COSIGN_PASSWORD` of the key whose public half bootstrap-infrastructure holds;
4. after the first publish, both GHCR packages (the image and `charts/<name>`) made public: the clusters and the release workflows read them without a credential;
5. a tenant entry in the platform catalog with `ingress.ports: [8080]`, `egress: [databases]` and `scrapePorts: [9090]`;
6. an entry in `BASELINES` (`_release_origin.py` of bootstrap-infrastructure), without which `release-pr.yml` opens no release pull request;
7. an entry in the observability add-on of the platform, so that the analysis has metrics, and then `vilna-service.metrics.serviceMonitor.enabled: true` in the values, without which nothing is scraped;
8. no release App: leave `VILNACRM_APP_ID` and `VILNACRM_APP_PRIVATE_KEY` unset (see the known limitation below).

**Known limitation.** The history check of `release-pr.yml` accepts a commit of the release App only when it changes `CHANGELOG.md` and `package.json`. `release.yml` of this template also changes `Cargo.toml` and `Cargo.lock`, so after its first version commit nothing can be released. A publishing service therefore keeps the release App unset, and uses the token flavour of the template sync, until bootstrap-infrastructure accepts the Cargo files.

## Release, canary and rollback

The service has no promote workflow. The organisation's `release-pr.yml` opens a pull request that writes `deploy/chart/release.yaml`; `.github/workflows/service-ci.yml` refuses any other change of that file. Its merge releases to test.

**Promotion to prod is not possible today for a service behind the API gateway.** `promote.yml` promotes only a service that has an entry in `SITES` (`_site_probe.py`) with public hosts that answer `version.json` with the released commit. This service has neither, and the platform offers no other way yet.

Both environments release by canary. After each weight the analysis judges error rate, p95 latency and restarts, and a failure aborts the rollout: test uses 50 %, prod 25 % and 50 %. Below `analysis.minRequestRate` (0.5 requests per second) the rollout pauses, and the first release of an environment has no canary.

The canary shifts weights on the `HTTPRoute`, so the analysis needs that route. Two limits follow:

- The route attaches to the edge `Gateway`. A service whose tenant entry has `ingress.from: api-gateway` receives its traffic through the API gateway, not through this route, so the canary does not judge it. This is a gap of the platform, to be agreed with its owners before the service relies on the canary.
- A service behind the edge with little traffic can set `vilna-service.syntheticLoad.enabled: true` (paths outside `/api`), when the platform grants it `syntheticLoad`.

Rollback: test has none, because the shape check admits only newer releases. The cluster aborts a bad canary; the way out is to revert the code on `main` and merge the next release pull request. In prod, once a service can be promoted, the organisation's rollback adds a new commit to the deploy/prod branch, and an issue labelled `hold-prod` stops promotions at once.

## Migration and workers

Both are off, because the platform project of a service behind the edge admits no `Job` and no `Deployment`. Turn them on only when the platform admits them. The [post-sync gate](operations.md#post-sync-gate) is off for the same reason.

- `migrate.enabled: true` renders an Argo CD PreSync Job that runs `service migrate` with only `DATABASE_URL` from the Secret.
- `workers.outboxRelay.enabled` and `workers.consume.enabled` render one Deployment each (`outbox-relay`, `consume`), probed by `service healthcheck --worker`.

Without the Job, run the migration as a platform operation before the release, and keep every migration compatible with the previous release.

### Worker metrics and network

A worker answers `GET /metrics` on its port `metrics` (9090). With `metrics.serviceMonitor.enabled` the chart gives each enabled worker a headless Service and a `ServiceMonitor` of its own, because the one of the library selects only the app. The platform project of a service behind the edge (`ingress.from: edge`) admits no `ServiceMonitor` at all today, the library's included, so leave the switch off there until it does.

A worker pod carries the egress classes `databases` and `kafka`, and the migration Job `databases`, whatever the app has; set `workers.<name>.egress` when a consumer needs more. The tenant entry must grant every class that a pod carries.

## Check the chart

```sh
make validate-chart
make validate-delivery-contract
```

`validate-chart` checks the chart name, that no secret is in a values file, that the chart is thin, the digest of the pulled library, lint, two identical renders per environment, the schemas and the unit tests. The job `repository-checks` also checks each render against the admission rules of the platform, from a pinned commit of bootstrap-infrastructure; locally, set `PLATFORM_ADMISSION_CHECKER` to the path of its admission script.
