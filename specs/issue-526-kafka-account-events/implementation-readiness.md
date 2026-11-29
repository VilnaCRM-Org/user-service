# Implementation readiness: account notification events

Predecessors: [`prd.md`](prd.md), [`architecture.md`](architecture.md), [`epics.md`](epics.md).

## Checks

| Check                                                                           | Result                                                                                                                                       |
| ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Every issue acceptance criterion is testable or has a stated assumption         | PASS: AC1 to AC6, AC8 are tested; AC7 and AC9 belong to notification-service and are listed as open points                                   |
| The consumer contract was read from its sources, not assumed                    | PASS: `envelope.rs`, `streaming-protocol.md`, ADRs 0013, 0015, 0017, issues #16 and #22                                                      |
| Gaps in the consumer contract are named and not patched in notification-service | PASS: `research.md` section 2                                                                                                                |
| Every requirement is traced to a story and a test                               | PASS: `prd.md` traceability, `epics.md`                                                                                                      |
| No protected configuration is changed                                           | PASS: `psalm.xml`, `phpinsights*.php`, `phpmd*.xml`, `infection.json5` untouched. `deptrac.yaml` changed in main separately (PR #556), so this branch does not change it; Deptrac coverage solved in a workflow (D9) |
| Layering and directory rules                                                    | PASS: only existing directories (`Factory`, `EventSubscriber`, `Message`, `MessageHandler`, `Bus`, `Factory`, `DTO`)                         |
| New dependency justified                                                        | PASS: `ext-rdkafka` (architecture D2)                                                                                                        |
| Rollout safe                                                                    | PASS: NFR7; events carry only additive fields; the queue is new                                                                              |
| Rollback                                                                        | Set `ACCOUNT_NOTIFICATIONS_ENABLED=false` first: it stops new events from being queued. Then stop the `messenger-consume-notification-events` Supervisor program, so that the backlog is not published, and only after that inspect, redrive or purge `notification-events` and `failed-notification-events`. Draining the transport alone would publish the backlog to every subscriber of the type until notification-service#16 ships. No data migration                                              |

## Verdict: PASS with open risks

Open risks the reviewers should look at: the unverified Docker and setup-php builds of `rdkafka`; the unpinned extension
version; the Behat and integration tests that need Redis, MongoDB and Kafka and could not run where this was written;
the behaviour of `RdKafka\Conf::dump()` keys in `RdKafkaConfFactoryTest` against the real library.
