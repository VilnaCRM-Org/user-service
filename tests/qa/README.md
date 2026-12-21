# QA harness

A black-box harness that drives the running service over HTTP. It is the executable form of
`specs/621-rust-rewrite/qa/test-cases.md` (that document is generated from it) and produces the results of
`specs/621-rust-rewrite/qa/test-report.md`.

## What it needs

- Docker (start `dockerd` yourself in a cloud shell) and the `service` binary or image.
- Python 3 with `requests`, `PyJWT`, `cryptography`, `jsonschema`, `PyYAML` and `Pillow`.

## Start the stack

```bash
# 1. the image: either the repository build (`make build-prod-image`, tag it user-service-app:prod) ...
docker build --target prod -t user-service-app:prod .
# ... or, when the container build cannot reach the registry through a proxy, build on the host and package it like the `prod` stage:
SQLX_OFFLINE=true cargo build --release --locked -p service --bin service
tests/qa/package-image.sh            # target/release/service -> user-service-app:prod (distroless, uid 10001)

# 2. the stack: the load-test compose project plus tests/qa/docker-compose.qa.yml
tests/qa/run-stack.sh up             # waits for every health check
tests/qa/run-stack.sh down           # removes it with its volumes
```

The QA override adds the event consumer, enables `OAUTH_AUTHORIZE_IMPLICIT_CONSENT` (there is no consent screen), and starts a
second application container, `app-rl` (port 18082), that keeps the production default rate limits; the main container (port
18081) has them lifted so that functional cases do not trip them. Mailpit is on 18025.

## Run

```bash
python3 tests/qa/run_qa.py                    # every case, results in results.json
python3 tests/qa/run_qa.py --only TFA,OA      # cases whose id starts with one of the prefixes
python3 tests/qa/run_qa.py --workers 4        # thread pool size of the parallel phase (default 8)
python3 tests/qa/gen_docs.py results.json     # regenerate test-cases.md and test-report.md
```

Cases run in two phases: the parallel ones, then the serial ones (mailbox counts, rate limits, dependency outages, the log scan, which
is last). Every case creates its own accounts (`qa-<run>-...@example.test`), so a run can be repeated against the same stack. The
resilience cases stop and start `valkey`, `database`, `kafka`, `mailpit`, `flags` and restart `app`; they restore what they stop.

Environment: `QA_BASE` (default `http://127.0.0.1:18081`), `QA_RL_BASE` (`http://127.0.0.1:18082`), `QA_MAILPIT`
(`http://127.0.0.1:18025`), `QA_PROJECT` (`user-service-qa`), `QA_RUN` (the id used in the generated addresses).

## Layout

| File | Content |
| --- | --- |
| `registry.py` | the `@case` decorator and the `matrix` helper; the metadata is what `test-cases.md` prints |
| `qa_lib.py` | HTTP client, fixtures (register, confirm, sign in, 2FA), Mailpit access, TOTP, JWT forging, OpenAPI response validation |
| `cases_*.py` | the cases, one module per area (`cases_zlogs.py` is last on purpose) |
| `run_qa.py` | runner and `results.json` writer |
| `gen_docs.py`, `report_data.py` | document generator and the hand-written part of the report (defects, by-design findings, gaps, gates) |
| `docker-compose.qa.yml`, `run-stack.sh`, `package-image.sh`, `Dockerfile.package` | the stack |

A case result is `PASS`, `FAIL` (assertion), `ERROR` (harness or unexpected exception), `BLOCKED` (cannot run here, with the reason)
or `KNOWN-FAIL` (a case tagged `KNOWN` for a defect owned by someone else).
