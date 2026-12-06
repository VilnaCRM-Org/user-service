---
stepsCompleted: [requirements, traceability]
bmalphCommand: create-prd
project_name: 'VilnaCRM User Service'
issue: 472
date: '2026-12-01'
---

# PRD - Disable the OAuth2 password grant (#472)

Predecessors: [research.md](research.md), [brief.md](brief.md)

## Functional requirements

| Id   | Requirement                                                                                                                | Issue AC                               |
| ---- | -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| FR-1 | `POST /api/oauth/token` with `grant_type=password` returns 400 with `error: unsupported_grant_type`, whatever the body.    | Exploit path is closed                 |
| FR-2 | `client_credentials`, `authorization_code` and `refresh_token` grants still return tokens.                                 | No regression of other grants          |
| FR-3 | No code path issues tokens from a password without lockout and 2FA: the user-resolve listener and its helpers are removed. | Lockout and 2FA cannot be bypassed     |
| FR-4 | A regression test at integration and Behat level proves FR-1 and FR-2 stay true.                                           | Regression test proves it stays closed |

## Non-functional requirements

| Id    | Requirement                                                                                                                                                                            |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| NFR-1 | Security: closes CWE-287, CWE-307 and CWE-308 on the token endpoint; no configuration block (`when@test` or other) re-enables the grant.                                               |
| NFR-2 | Compatibility: clients of the password grant migrate to `POST /api/signin`; the break is intended and called out in the PR and docs.                                                   |
| NFR-3 | Contract: the OpenAPI factory and `.github/openapi-spec/spec.yaml` no longer list the `grant_type=password` value, nor the `username` and `password` request fields of the token body. |
| NFR-4 | Docs: `docs/user-guide.md`, `docs/security.md` and `docs/advanced-configuration.md` agree with the behaviour.                                                                          |
| NFR-5 | Quality: no orphaned public method (Psalm), PHP Insights and Deptrac unchanged, Infection MSI stays 100%.                                                                              |

> Assumption: the 400 body is the stock league `unsupported_grant_type` response, already
> documented by `UnsupportedTypeFactory`, so no new response factory is needed.
