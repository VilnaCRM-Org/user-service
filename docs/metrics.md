# Metrics

Every process that serves metrics writes the Prometheus text exposition (version 0.0.4) of the same
catalogue on `GET /metrics` of the management listener (`APP_HOST`, `APP_MANAGEMENT_PORT`, default
`0.0.0.0:9090`). The listener is never reachable through the gateway routes and is not part of the
OpenAPI contract. The catalogue lives in `crates/shared/domain/src/metrics.rs`: a caller cannot invent
a metric or a label, a label that a metric does not declare is dropped, and a metric with labels holds
at most 256 series (the next value is counted under `other`). Labels never carry a user id, an e-mail
address, a token or a raw path.

## Which process exposes what

| Process | Port | Metrics it records |
| --- | --- | --- |
| `service serve` (web pods) | 9090 | request counters and the duration histogram, the calls to Valkey (failures and duration), the business counters, lockouts, rate-limiter counters, the database pool gauges, the outbox and mail backlog gauges |
| `service outbox-relay` | 9090 | `user_service_outbox_publish_failures_total` and the database pool gauges |
| `service consume` | 9090 | the consumer counters and timestamps and the database pool gauges |
| `service mail-relay` | 9090 | the database pool gauges |

Every metric of the catalogue is exposed by every process, with zero for what the process never
records. A scrape of a worker therefore shows zero backlog gauges: read the backlog gauges from the web
pods and take the `max` over them, because every web pod samples the same tables.

`replay-outbox` and `redrive` are short commands and serve nothing.

## Counters

| Name | Labels | Recorded by | Meaning |
| --- | --- | --- | --- |
| `user_service_endpoint_invocations_total` | `endpoint`, `operation` | HTTP middleware | requests to an API route (not `/api/health`) |
| `user_service_endpoint_operations_total` | `endpoint`, `operation`, `status` | HTTP middleware | completed requests by status class |
| `user_service_users_registered_total` | none | registration | users registered |
| `user_service_users_updated_total` | none | profile changes | users updated |
| `user_service_password_reset_requests_total` | none | password reset | requests accepted |
| `user_service_event_subscriber_failures_total` | `subscriber` | event bus | subscribers that failed |
| `user_service_outbox_publish_failures_total` | `reason` (`broker`, `lease_lost`, `rejected`, `settle_failed`) | `outbox-relay` | messages the broker did not take (`broker`), and messages published but not marked because the lease on them ran out and another relay claimed them, so they are published again (`lease_lost`), a record that the broker refused for good and the relay skipped (`rejected`), and a marking of published rows that failed twice (`settle_failed`) |
| `user_service_client_address_fallbacks_total` | none | client-address middleware | requests with a forwarded header whose client address fell back to the peer address: the peer is not trusted, or an entry is not an address; a request without the header is not counted |
| `user_service_account_lockouts_total` | none | sign-in | accounts locked by the failure that reached the limit (a request refused while the lock stands is not counted again) |
| `user_service_rate_limit_rejections_total` | `limiter` | rate-limit middleware | requests answered `429`, by limiter of the catalogue |
| `user_service_rate_limit_store_failures_total` | none | breaker of Valkey, rate-limit middleware | calls to Valkey that failed and decide a request (rate limits, resends, both lockouts, social states), also those that the database made good, but none of the read cache and not the call with which the health check asks Valkey itself (the rate limit of that request counts); and requests that were refused with `503` because neither store answered |
| `user_service_valkey_breaker_opened_total` | none | breaker of Valkey | how often the breaker opened |
| `user_service_store_fallback_total` | `use` (`rate_limit`, `lockout`, `second_factor`, `social_state`, `resend`), `outcome` (`served`, `failed`) | standby of Valkey | uses that the database served in place of Valkey, and uses of the database that failed; the lockouts and the social states ask it also while Valkey answers |
| `user_service_valkey_call_failures_total` | `stage` (`ping`, `connect`, `command`), `reason` (`timeout`, `error`) | Valkey client | calls to Valkey that failed, of every user of the client (rate limiter, caches, lockout, health probe) |
| `user_service_consumer_messages_consumed_total` | `topic` | `consume` | messages applied, already applied or without a handler; the `.retry` suffix is dropped from the topic |
| `user_service_consumer_messages_failed_total` | `topic` | `consume` | messages sent to the retry or dead-letter topic |
| `user_service_consumer_messages_dropped_total` | `topic` | `consume` | messages committed past because the broker refused the dead letter |

`operation` is the HTTP method in lower case, `endpoint` the route template (`/api/users/{id}`),
`status` the class of the response status (`2xx`, `3xx`, `4xx`, `5xx`). Adding `operation` to
`user_service_endpoint_operations_total` changed no name; a query that sums by `endpoint` and `status`
keeps working.

`user_service_valkey_call_failures_total` counts calls and `user_service_rate_limit_store_failures_total`
counts uses, so the two do not add up. One request can fail at `ping` and then at `connect`. A `ping`
that failed before a new connection opened in time is counted here and fails no request. A caller that
went away and a reply of an unexpected shape are not counted here. The six series exist at zero from the
start of a web pod. The reason is not a label of the older counter, because that one would then have no
series before its first failure, and the canary analysis reads a missing series as a failure. To see what
fails: `sum by (pod, stage, reason) (increase(user_service_valkey_call_failures_total[15m]))`.

## Histograms

| Name | Labels | Buckets (seconds) |
| --- | --- | --- |
| `user_service_http_request_duration_seconds` | `endpoint`, `operation`, `status` | 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, `+Inf` |
| `user_service_valkey_call_duration_seconds` | `stage` | the same |
| `user_service_store_fallback_duration_seconds` | none | the same |

The series are `_bucket{le=...}`, `_sum` and `_count`. The duration of a request runs from the arrival of the
request in the metrics layer to the response, so it includes the layers inside it (panic guard, time
budget, rate limiters) and not the request id and trace layers outside it. Requests outside `/api`, the
health check and unmatched routes are not observed. A p95 is
`histogram_quantile(0.95, sum by (le) (rate(user_service_http_request_duration_seconds_bucket[5m])))`.

The duration of a call to Valkey is observed only when the call was answered in time. The answers between
0.25 and 0.5 seconds are those that the default `VALKEY_COMMAND_TIMEOUT` of 250 milliseconds would have
failed (`stage` `ping` and `command`).

## Gauges

| Name | Process | Meaning |
| --- | --- | --- |
| `user_service_http_open_connections` | web | open connections of the API listener; at `HTTP_MAX_CONNECTIONS` no new one is accepted |
| `user_service_valkey_breaker_open` | web | 1 while the breaker is open and the database stands in for Valkey, a failed probe included; 0 otherwise |
| `user_service_outbox_pending` | web | outbox messages not yet published |
| `user_service_outbox_oldest_age_seconds` | web | age of the oldest unpublished outbox message, 0 when none waits |
| `user_service_mail_delivery_backlog` | web | mail deliveries with status `pending` |
| `user_service_mail_deliveries_failed_unacknowledged` | web | mail deliveries with status `failed` (there is no acknowledgement yet, so every failed delivery counts) |
| `user_service_signup_mails_today` | web | sign-up mails ordered since midnight UTC, counted while `SIGNUP_MAIL_DAILY_LIMIT` is above 0 |
| `user_service_signup_mail_daily_limit` | web | sign-up mails that a day may order (`SIGNUP_MAIL_DAILY_LIMIT`); 0 is no limit |
| `user_service_db_pool_max_connections` | all | most connections the pool opens (`DATABASE_MAX_CONNECTIONS`) |
| `user_service_db_pool_open_connections` | all | connections the pool holds open |
| `user_service_db_pool_idle_connections` | all | open connections nobody uses |
| `user_service_db_pool_in_use_connections` | all | open connections a query uses; saturation is `in_use / max` |
| `user_service_consumer_last_poll_timestamp_seconds` | `consume` | Unix time of the last successful poll of the broker; 0 until the first one |
| `user_service_consumer_last_processed_timestamp_seconds` | `consume` | Unix time of the last handled message; 0 until the first one |
| `user_service_consumer_lag` | `consume` | records of the events and retry topics that the consumer group has not committed |
| `user_service_dead_letter_messages` | `consume` | records of the dead-letter topic that no redrive has republished |
| `user_service_consumer_backlog_last_success_timestamp_seconds` | `consume` | Unix time of the last sample that read both of the two above; 0 until the first one |

The pool and backlog gauges are sampled every 15 seconds by a task of the process, not on scrape, so a
scrape never waits for the database. The pool gauges read the pool in memory. The backlog gauges run
four queries on the pool: one over the unpublished outbox rows (a `count` and a `min(occurred_at)`,
served by the partial index `outbox_messages_pending_idx`), one that counts the `pending` mail deliveries
(served by `mail_deliveries_due_idx`), one that counts the `failed` ones (no index covers them, so it
reads the table, which holds the deliveries of the retention only) and one that reads the row of today in
`signup_mail_days` by its key. They are plain statements, safe
behind `PgBouncer` in transaction mode. When the database cannot answer, the gauges keep their last values and the sampler
logs `the backlog gauges keep their last values`; the `/api/health` readiness probe tells the database
is down.

Every `consume` replica reports the lag and the dead letters of the whole group, so take the `max`
over them. It reads both from the broker every 15 seconds with `ListOffsets` and `OffsetFetch`
(`Describe` on the topics and `Read` on the groups; nothing is joined or committed). A partition
without a commit counts from the oldest record kept. The two are read one by one: when the broker
cannot answer for every partition of one, that gauge keeps its last value (0 if it never had one), the
other stays fresh, the sampler logs `a consumer backlog gauge keeps its last value` and
`user_service_consumer_backlog_last_success_timestamp_seconds` stops advancing. The alert `UserServiceConsumerBacklogStale` fires when the event consumer's value has been more than 10 minutes old or still 0 for 5 minutes (about 15 minutes after the last read).
A stalled consumer also shows as a stale `user_service_consumer_last_poll_timestamp_seconds`.

## Adding a metric

Add the variant to the enum in `crates/shared/domain/src/metrics.rs` with its name (prefix
`user_service_`, suffix `_total` for a counter), help text ending in a full stop and labels, record it
through the `Metrics` port, and add its row here. The unit tests of the catalogue check the prefix, the
suffix, the help text and the uniqueness; `make observability-lint` checks that every metric of a rule
or a dashboard is in the catalogue.
