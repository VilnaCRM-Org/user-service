---
stepsCompleted: [epics, stories, dispatch]
bmalphCommand: create-epics-stories
project_name: 'VilnaCRM User Service'
issue: 520
date: '2026-11-28'
---

# Epics and stories - Social provider linking (#520)

## Epic 1 - Link, list and unlink social providers

| Story                      | Scope                                                                                                                                | Dispatch             |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | -------------------- |
| 1.1 Persistence            | Repository `findByUserId/delete`, `UnlinkedSocialIdentity` + mapping, `User.hasPassword`, state `linkUserId`.                        | independent          |
| 1.2 Start link             | `StepUpAuthenticationValidator` (reused from #547), `StartSocialLinkCommand(+Handler)`, controller, route, OpenAPI factory, limiter. | dependent on 1.1     |
| 1.3 Finish link            | `OAuthLinkCallbackHandler`, `SocialIdentityLinker::linkToUser`, callback redirect, redirect URL factory, events.                     | dependent on 1.1     |
| 1.4 List and unlink        | `SocialIdentityCollectionProvider`, `SocialIdentityUnlinker`, unlink command/handler/resolver, GraphQL config, limiter.              | dependent on 1.1     |
| 1.5 Sign-in guard          | `SocialIdentityLinker::link` refuses a provider account the user unlinked.                                                           | dependent on 1.1     |
| 1.6 Contracts, docs, tests | OpenAPI and GraphQL snapshots, Behat, unit and integration tests, docs.                                                              | dependent on 1.2-1.5 |

Each story is done when its unit tests pass at 100% line coverage and the quality gates of
`AGENTS.md` (section "Quality Gates") are green in CI.
