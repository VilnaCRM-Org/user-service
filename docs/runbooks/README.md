# Runbooks

One runbook for each alert of the `PrometheusRule` of the chart (`deploy/chart/templates/prometheusrule.yaml.txt`). The file is named after the alert and the `runbook_url` annotation of the alert points at it. Each runbook gives the meaning, the impact, the diagnosis commands (`kubectl`, `psql`, `valkey-cli`) and the mitigation. `make observability-lint` fails on an alert without a runbook and on a runbook without an alert.

The alerts need kube-state-metrics. `UserServiceWebNotReady`, `UserServicePodRestarting` and the pod panels of the dashboard find the pods of the service through `kube_pod_owner`, and stay silent or empty without that series. The platform does not export it yet ([platform.md](../platform.md), "Observability").

| Alert                                                                                       | Severity | What it covers                                                                          |
| ------------------------------------------------------------------------------------------- | -------- | --------------------------------------------------------------------------------------- |
| [UserServiceSigninErrorBudgetBurnFast](UserServiceSigninErrorBudgetBurnFast.md)             | critical | 99.5 % availability SLO of sign-in, 14.4 times burn over 1 hour and 5 minutes           |
| [UserServiceSigninErrorBudgetBurnSlow](UserServiceSigninErrorBudgetBurnSlow.md)             | warning  | the same, 6 times burn over 6 hours and 30 minutes                                      |
| [UserServiceRegistrationErrorBudgetBurnFast](UserServiceRegistrationErrorBudgetBurnFast.md) | critical | 99.5 % availability SLO of registration, fast burn                                      |
| [UserServiceRegistrationErrorBudgetBurnSlow](UserServiceRegistrationErrorBudgetBurnSlow.md) | warning  | the same, slow burn                                                                     |
| [UserServiceTargetDown](UserServiceTargetDown.md)                                           | critical | a web pod does not answer its metrics scrape                                            |
| [UserServiceWebNotReady](UserServiceWebNotReady.md)                                         | critical | most web pods fail readiness: database pool, pooler, Valkey (rate limiter) or a rollout |
| [UserServiceConnectionsNearCap](UserServiceConnectionsNearCap.md)                           | warning  | a web pod is near the connection limit of its API listener                              |
| [UserServiceWorkerUnavailable](UserServiceWorkerUnavailable.md)                             | critical | a worker Deployment has no available pod                                                |
| [UserServicePodRestarting](UserServicePodRestarting.md)                                     | warning  | a container restarts more than twice in 30 minutes                                      |
| [UserServiceSigninFailures](UserServiceSigninFailures.md)                                   | warning  | most sign-ins are refused: guessed passwords, a broken client or a rate limit           |
| [UserServiceAccountLockouts](UserServiceAccountLockouts.md)                                 | warning  | many accounts are locked after too many failed sign-ins                                 |
| [UserServiceClientAddressFallback](UserServiceClientAddressFallback.md)                     | warning  | the gateway CIDRs do not match, rate limits act on the gateway address                  |
| [UserServiceOutboxBacklog](UserServiceOutboxBacklog.md)                                     | warning  | too many unpublished outbox messages                                                    |
| [UserServiceOutboxOldestMessageAge](UserServiceOutboxOldestMessageAge.md)                   | critical | the oldest unpublished outbox message is too old                                        |
| [UserServiceOutboxPublishFailures](UserServiceOutboxPublishFailures.md)                     | warning  | the broker does not take outbox messages                                                |
| [UserServiceMailBacklog](UserServiceMailBacklog.md)                                         | warning  | mails wait to be sent                                                                   |
| [UserServiceMailDeliveriesFailed](UserServiceMailDeliveriesFailed.md)                       | warning  | failed mail deliveries (dead letters) wait for an operator                              |
| [UserServiceEventSubscriberFailures](UserServiceEventSubscriberFailures.md)                 | warning  | a subscriber of the event consumer keeps failing                                        |
| [UserServiceConsumerLag](UserServiceConsumerLag.md)                                         | warning  | the event consumer is behind its topics                                                 |
| [UserServiceDeadLetters](UserServiceDeadLetters.md)                                         | warning  | dead letters of the events topic wait for a redrive                                     |
| [UserServiceConsumerBacklogStale](UserServiceConsumerBacklogStale.md)                       | warning  | the event consumer has not read its backlog from the broker                             |

## Signals without an alert

The service exports the metric catalogue of `crates/shared/domain/src/metrics.rs` and nothing else, and these signals are exported but have no alert of their own yet: request latency (a histogram, and `make observability-lint` cannot check a histogram yet; the p95 budgets are proven by the k6 scenarios), database pool saturation (`user_service_db_pool_*`) and failures of the rate-limiter store (`user_service_rate_limit_store_failures_total`). Pool saturation and a down Valkey show up as `UserServiceWebNotReady` (the readiness probe checks both), and consumer failures as `UserServiceEventSubscriberFailures`. An alert comes with its test and its runbook.

## Routing and dashboard

The platform routes an alert of this chart to Slack and to a GitHub issue by its `severity` label: `critical` pages, `warning` is a ticket. `make observability-lint` fails on an alert that carries neither. The routes themselves belong to the platform and are not in this repository.

The chart ships `deploy/observability/dashboards/` as the ConfigMap `<release>-user-service-dashboards`, labelled with `observability.dashboards.labels` (default `grafana_dashboard: "1"`; set the label that the dashboard loader of the platform selects). Edit the dashboard in `deploy/observability/dashboards/` and copy it to `deploy/chart/files/dashboards/`. The pod panels find pods by the chart's object names and, for a release whose names lack `user-service` (an override, or a long name that cuts it off), by the scraped pods of the service: those whose service or worker role exported `user_service_db_pool_max_connections` in the past day, so that other applications of the namespace stay out and a crashing release stays in. For such a release a pod with no scrape target yet (not scheduled) is not counted, and "Workers available" counts, for each release and role, the worker pods whose listeners all answer a scrape (0 when none does, no data when the release has no worker pod). Such a release that has never answered a scrape, or has been crashing for more than a day, shows no data in the pod panels: "no data" can mean down there. Releases that share a namespace are not fully separated: the name match counts every release named after the chart, and the worker series carry no label of the web service that `$service` selects. `make observability-lint` tests these cases (`scripts/service/dashboard-test.py`).
