---
stepsCompleted: [epics, stories, dispatch]
bmalphCommand: create-epics-stories
project_name: 'VilnaCRM User Service'
issue: 472
date: '2026-12-01'
---

# Epics and stories - Disable the OAuth2 password grant (#472)

Predecessors: [prd.md](prd.md), [architecture.md](architecture.md)

## Epic 1 - Close the password-grant bypass

| Story                   | Scope                                                                                            | Dispatch                 |
| ----------------------- | ------------------------------------------------------------------------------------------------ | ------------------------ |
| 1.1 Disable the grant   | Config flag, remove the listener, its registration and unit test, integration test (FR-1..FR-3). | independent              |
| 1.2 Contract and docs   | OpenAPI factory, its unit test, `spec.yaml`, user guide and security docs (NFR-3, NFR-4).        | independent              |
| 1.3 Behat regression    | Story 4.4 and `oauth.feature` scenarios, remove unused steps and input class (FR-4).             | dependent on 1.1         |

Each story is done when its tests pass and the quality gates of `AGENTS.md` are green in CI.
