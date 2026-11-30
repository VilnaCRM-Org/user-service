# Implementation readiness (#518)

- Problem, security decision and ACs are stated and testable: PASS
- Every acceptance criterion maps to a unit/integration test and a Behat scenario (see epics.md): PASS
- Dependencies: #537 (fix-main-ci), #540 (own e-mail), #542 (current password policy) merged into the branch: PASS
- #477 / #528 are not merged: the flow carries its own bound tokens and links: documented
- No quality configuration or threshold touched: PASS
- Docker unavailable locally: Behat, integration tests, Psalm and Infection are left to CI/QA: documented
