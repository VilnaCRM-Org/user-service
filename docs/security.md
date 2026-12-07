# Security

This document outlines the security measures and best practices implemented in the User Service project. Our goal is to maintain the highest standards of security to protect our data and operations from unauthorized access and vulnerabilities.

## Security Best Practices

### Code Reviews

- **Peer Review:** All code changes are subject to peer review before being merged into the main branch. This ensures that more than one set of eyes has examined the logic and security implications of the changes.

### Code Analysis and Quality Checks

Our CI/CD pipeline incorporates several automated tools to ensure code quality and detect security vulnerabilities:

- **Psalm:** Psalm is integrated into your workflows to perform static code analysis. This tool is
  crucial for identifying potential errors and security risks in the code without executing it. By
  analyzing code statically, Psalm can detect issues like type mismatches, unnecessary condition
  checks, and more. The configuration in your pipeline not only checks for common issues but also
  includes a security analysis step, which specifically looks for security vulnerabilities. This
  means developers need to ensure their code is not only functionally correct but also adheres to
  security best practices to pass the CI checks
- **PHP Insights:** PHP Insights is another tool in your arsenal, focused on maintaining high code
  quality standards. It provides an instant PHP quality check, analyzing code for adherence to
  coding standards, architecture, complexity, and more. By integrating PHP Insights into your CI
  pipeline, you enforce a consistent code quality standard across the project. Developers are
  encouraged to write clean, maintainable, and efficient code to meet the criteria set by PHP
  Insights.

Both tools play a significant role in your development process:

- **Early Detection:** They help in the early detection of issues, which can significantly reduce the time and cost associated with fixing bugs in later stages of development.
- **Code Quality and Security:** By enforcing coding standards and detecting security vulnerabilities, they ensure that the codebase remains robust, secure, and easy to maintain.
- **Developer Education:** Continuous feedback from these tools educates developers about best practices in coding and security, gradually improving the overall quality of contributions.

### Dependency Management

We regularly update project dependencies to mitigate vulnerabilities in third-party packages:

- **Dependabot:** [Dependabot](https://github.com/dependabot) is a vital tool integrated into our GitHub repository to monitor the dependencies in `composer.json`,
  the `tests/Load` npm packages, the Dockerfiles (`/`, `docker/spectral`, `tests/Load`), the compose files and the workflows for known vulnerabilities.
  When Dependabot detects a vulnerable dependency, it automatically opens a pull request to update the dependency to a secure version, and we fix it ASAP.
  Dependabot pull requests run every secret-free required workflow like any other pull request. The only
  guards left skip what a Dependabot pull request cannot do with its read-only token and no secrets: the
  Codecov coverage copy and upload (`secrets.CODECOV_TOKEN`), the Psalm SARIF upload (`security-events: write`)
  and the GraphQL Inspector check run (`checks: write`).
  `tests/CLI/bats/workflow_dependabot_guard_tests.bats` enforces this allowlist.
- **Snyk:** [Snyk](https://snyk.io/) is a leading security platform that helps ensure code security
  by identifying and fixing vulnerabilities in open-source dependencies and container images. It
  provides real-time scanning and alerts for vulnerabilities, allowing developers to address issues
  promptly to maintain the security of their applications. By integrating Snyk into CI/CD pipelines,
  teams can automate vulnerability checks and prioritize fixing warnings as soon as they arise,
  thereby minimizing the risk of security breaches.

### Testing

- Comprehensive **unit and integration tests** are run to ensure the security and functionality of our code.
- **End-to-end tests** verify the application's behavior from the user's perspective, ensuring that security controls are effective.
- **Load tests** are conducted to ensure the application can handle high traffic without compromising security.

### OAuth Grant Policy

- Password grant is disabled by design (`enable_password_grant: false`): `grant_type=password` returns `400 unsupported_grant_type`. Passwords authenticate only through the sign-in flow (`POST /api/signin` or the GraphQL `signInUser` mutation), which enforces account lockout and two-factor authentication; the token endpoint has no password path that could bypass them.
- Supported interactive flow is authorization code with PKCE; machine-to-machine uses client credentials grant.

### OAuth Encryption Key Policy

- Root `.env` keeps `OAUTH_ENCRYPTION_KEY` empty.
- Non-production environments must define the key in environment-specific files.
- Production must define `OAUTH_ENCRYPTION_KEY` via deployment secrets; runtime validation fails fast when it is empty.

### Production Secrets Boot Guard

`composer dump-env prod` bakes the root `.env` into the production image, so the
development defaults committed there (`APP_SECRET=2e222659c5b006df8d0e68cc33913706` and the `secret`
password inside `MONGODB_URL=mongodb://root:secret@database:27017`) must never reach a running
production container. `ProductionSecretsConfigurationListener` enforces this on every main request
and every console command (so the web workers and the messenger workers alike), and only when
`APP_ENV=prod`:

- `APP_SECRET` must be non-empty and different from the committed default.
- The password in `MONGODB_URL` (the variable the Doctrine ODM connection reads) must be non-empty
  and different from the committed `secret`. A URL without credentials counts as an empty password.
  The password is URL-decoded before the comparison, so `%73ecret` is refused too.

When either rule fails the application throws a `RuntimeException` such as
`Set APP_SECRET in production via deployment secrets: empty or default value.` and serves nothing.
Set both through deployment secrets (Kubernetes `Secret`, ECS task secrets), never in a committed
file. The container entrypoint's MongoDB readiness probe runs a console command, so when the
guard refuses it the entrypoint prints that probe's last output (the guard message) before exiting.
`dev`, `test`, `load_test` and `schemathesis` keep working with the committed defaults.
`MONGODB_PASSWORD` is only read by Docker Compose to initialise the local MongoDB container; the
application does not read it, so the guard checks `MONGODB_URL`.

### Two-Factor Secret Encryption at Rest

TOTP secrets are stored AES-256-GCM encrypted with `TWO_FACTOR_ENCRYPTION_KEY`. A stored secret that
does not decrypt is **never** used as a plain TOTP secret: `TwoFactorCodeValidator` treats it as
"no verifiable secret" and rejects the code with the same `401 Invalid two-factor code.` as a wrong
code, for sign-in, setup confirmation and the combined TOTP/recovery-code check.

Secrets saved before encryption was introduced are plain base32 and must be migrated once,
immediately after the release that removed the fallback is deployed (the command does not exist in
the previous image), with the production `TWO_FACTOR_ENCRYPTION_KEY` and
`php bin/console app:encrypt-plaintext-two-factor-secrets` (see the
[operational runbook](operational.md#two-factor-secret-encryption-migration)). Until the migration
has run, affected users cannot pass a TOTP check. They can still sign in with a recovery code only
if they have an unused one: recovery codes are created when TOTP setup is confirmed (or regenerated
afterwards), so a user who never confirmed setup has none.

### Refresh Token Rotation and Reuse Detection

Refresh tokens rotate on every use (`POST /api/token`): the presented token is marked rotated and a new one is issued.

- **One active token per session.** Once every overlapping issuance has finished its supersede step,
  the session holds at most one refresh token that is neither rotated nor revoked.
  `RefreshTokenIssuer` saves the new token first, then calls
  `AuthRefreshTokenRepositoryInterface::supersedeActiveBySessionId` with the new token's id. That
  `updateMany` marks every other still-active token of the session as rotated and grace-used. Each
  document update is atomic and there is no read-modify-write. Between the save and the supersede
  the session briefly holds two active tokens (for example the grace-retry successor and the token
  being replaced); the supersede closes that window. Because every issuance inserts first and
  supersedes the others after, at most one active token remains once every overlapping issuance has
  finished its supersede step; under true concurrency both tokens can end up superseded, so
  concurrent issuance fails closed (the next refresh of either trips theft detection and revokes the
  session) instead of forking.
- **Grace window.** A rotated token may be presented once more within `REFRESH_TOKEN_GRACE_WINDOW_SECONDS` (default 60), so a client that lost the response of a rotation can retry. The retry issues a new token and supersedes the successor that the first rotation issued, so the session still has exactly one live chain.
- **Reuse is theft.** A superseded token is rotated and grace-used. Presenting it after the grace
  window is `grace_period_expired`; inside the window, it is `superseded_rotation` if a later token
  has rotated, otherwise `double_grace_use`. Either way the whole session and all its refresh tokens
  are revoked and a CRITICAL audit log is emitted. An attacker who replays a rotated token inside
  the grace window therefore cannot keep a second, independent chain alive: the victim's next
  refresh revokes both.

### Account lockout

- Lockout is keyed on the normalised e-mail address (stored as a SHA-256 hash).
- 20 failed sign-ins within one hour lock the account for 15 minutes.
- The lock is set once, on the failure that reaches the threshold, and later attempts never extend it.
- The failure counter restarts when the lock is applied, so locking the account again needs a fresh run of 20 failures.
- Failures that arrive while the account is locked are not counted, so they cannot shorten the next run.
- A sustained attacker who knows the e-mail can still re-lock the account every 15 minutes at 20 failures per cycle; per-source throttling bounds that.
- The owner can recover through password reset, which clears the failures and the lock.
- Per-source throttling of sign-in attempts belongs to the API gateway. The in-app per-IP `signin_ip` and per-email `signin_email` limiters remain as an interim measure.

### PII-free logging

- Log call sites never pass e-mail addresses, passwords, tokens, secrets or recovery codes in a
  message or in the context. They identify the account by its user id (`userId`).
- Failed sign-ins log the client IP, the user agent and the reason. The user agent is untrusted,
  client-controlled input. These entries have no user id, because the e-mail may not belong to
  any account.
- Lockouts log the failed-attempt count and the lockout duration. The lock is keyed on the
  normalised e-mail address and is applied before any account lookup, also for addresses with no
  account, so that a locked unknown address behaves like a known one. For that reason the lockout
  entry carries no user id and no e-mail.
- OAuth failures log a fixed message with only the error code and the exception class. The
  provider's exception text is external and is never logged.
- Infrastructure and subscriber failures (cache, event bus, async subscribers, storage, metrics)
  are logged at `error` or `warning` with the exception message. That message is not guaranteed
  to be free of user data: a MongoDB duplicate-key error, for example, names the e-mail address.
  The redacting logger therefore scrubs e-mail addresses from the message and from every string value.
- `SensitiveDataRedactingLoggerPass` (registered in `Kernel`) wraps the default `logger` and every
  Monolog channel logger (`monolog.logger.*`, for example `request` and `security`) in
  `SensitiveDataRedactingLogger`, so framework logs, such as uncaught exception messages, are
  redacted too. It is a second line of defence:
  it replaces the value of any sensitive key in the context, at any depth, with `[REDACTED]`.
  The redaction itself lives in `SensitiveDataRedactionProcessor`, a plain class with no
  Monolog dependency.
- E-mail-shaped substrings, including quoted local parts such as `"alice"@example.com` and
  apostrophes such as `o'brien@example.com`, are replaced by `[REDACTED_EMAIL]` in the message
  and in every string value and string key of the context, at any depth (keys that collide after
  scrubbing get `#2`, `#3`, ... appended). Internationalized domains
  (`user@bücher.de`, `user@пример.рф`, `user@xn--bcher-kva.de`) and bracketed IP literals
  (`user@[127.0.0.1]`, `user@[IPv6:2001:db8::1]`) are matched too. Matching is byte-wise, so
  invalid UTF-8 elsewhere in a message never discards it. A string the matcher cannot process
  (for example when the PCRE backtrack limit is exhausted) becomes `[REDACTED_UNSCRUBBABLE]`.
- Monolog's `extra` (filled by processors, not by call sites) is not processed by the decorator.
  No Monolog processors are configured in this application, so `extra` stays empty.
- Objects in the context are reduced, because their properties cannot be checked by key. A
  throwable keeps its class, file and line, and its message is dropped. A
  `JsonSerializable` object is replaced by its redacted `jsonSerialize()` form, or by its class
  name when `jsonSerialize()` throws. A `Stringable`
  object is replaced by its string form with e-mail addresses scrubbed, or by its class name when
  `__toString()` throws. Any other object is replaced by its class name. Scalars and date-times
  are kept.
- Arrays and objects nested deeper than 9 levels (Monolog's `NormalizerFormatter` default) are
  replaced by `[TRUNCATED]`, so a self-referencing `JsonSerializable` cannot loop forever.
- Keys are compared case-insensitively, ignoring `_`, `-` and any other non-alphanumeric
  character, so `refresh_token`, `refreshToken` and `Refresh-Token` are the same key.
- A key is sensitive when it is exactly one of `code`, `codes`, `recoverycode`, `recoverycodes`,
  `otp`, `authorization` or `cookie`.
- A key is also sensitive when it ends in `email`, `password`, `passwd`, `token`, `secret` or
  `apikey`, optionally followed by `address`, `value` or `hash`. Examples: `attemptedEmail`,
  `emailAddress`, `emailHash`, `refresh_token`, `tokenValue`, `client_secret`.
- Other keys, such as `error_code` or `remainingCodes`, are kept.
- Apart from e-mail addresses, the decorator matches structured keys only. It does not scan
  message text or exception messages for other values, so new log calls must still keep
  user-supplied values out of both.
- The production `stdout_handler` logs at `info` and above (it was `debug`). The full audit trail
  (sign-in, two-factor, lockout, session, OAuth, recovery-code and refresh-token rotation and
  theft events) and the EMF business metrics are written at `info` or above, so they are still
  shipped. Only debug entries, such as per-event queue tracing, are no longer written in
  production. Lower the level only for a short, deliberate investigation.

### Batch registration size limit

`POST /api/users/batch` accepts at most `USER_BATCH_MAX_SIZE` users per request (default `100`).
Every entry costs a uniqueness lookup and a synchronous password hash, so an unbounded array
would tie up a worker (CWE-770). The size check lives in the `CreateUserBatch` constraint and
runs first inside a `Sequentially` constraint on `users`: an oversized payload gets a single
422 violation (`Batch must not contain more than {max} users`) before any per-entry validation,
database lookup or hashing happens. The limit is published as `maxItems` on the `users` array
in the OpenAPI contract. The endpoint additionally requires `ROLE_SERVICE`. The 422 applies only
when the body is within `REQUEST_BODY_MAX_SIZE_BYTES` (default `65536`); a larger body is rejected
earlier with HTTP 413 by the request body size listener, before batch validation runs. Callers with
more users must split them across several requests.

### Test-only hooks

The Schemathesis cleanup listener (`SchemathesisCleanupListener`) deletes users named in
the request body when a request to `/api/users` or `/api/users/batch` carries the
`X-Schemathesis-Test: cleanup-users` header and gets a 200 or 201 response; the HTTP method is
not checked. It exists only for the CI fuzzing harness. It is registered solely
in `config/services_schemathesis.yaml`, which is loaded only when `APP_ENV=schemathesis`, and
it is excluded from the `App\` autowiring in `config/services.yaml`. It also fails closed:
outside the `schemathesis` environment `SchemathesisCleanupResolver::matches()` returns false,
so the listener stops before reading the request body.

### GitHub CI Security Checks

Our CI pipeline incorporates security checks to ensure the ongoing security of the application:

- **Symfony Security Check:** The Symfony security check is part of our CI pipeline, ensuring that
  our Symfony application does not have known vulnerabilities. This check is performed by the
  Symfony CLI tool, which scans the project's dependencies against the Symfony security advisories
  database. You can check the
  [last Symfony security check run on main](https://github.com/VilnaCRM-Org/user-service/actions/workflows/symfony.yml?query=branch%3Amain).

## CI credential isolation

A workflow that runs pull-request code must never hold a write-capable credential (the
VilnaCRM GitHub App token, a signing key or its passphrase, a `contents: write` token). The
workflow file of a `pull_request` run comes from the pull request itself, so a job inside such a
workflow can never be made safe by its own steps: the PR can edit the job to print the secret.

The repository therefore has **no privileged pull-request automation**. No workflow uses the
`workflow_run` or `pull_request_target` trigger. The guarantee for `pull_request` workflows is: no
repository-write credential (`contents: write`, `packages: write`) and no token-minting secret (the
GitHub App id and private key, a signing key). Nothing commits to a contributor's branch.
`make check-workflow-secret-isolation` (part of `make ci`) enforces it, and
`tests/CLI/bats/workflow_hardening_tests.bats` enforces the absence of `workflow_run` and
`pull_request_target`. Three narrow exceptions exist, none of which can write repository content:

- `tests.yml` passes the upload-only `CODECOV_TOKEN` to the Codecov upload (see
  [Accepted residual risk: CODECOV_TOKEN](#accepted-residual-risk-codecov_token));
- the GraphQL Inspector job of `graphql-diff.yml` holds `checks: write` to create a check run;
- `psalm.yml` holds `security-events: write` to upload SARIF to code scanning.

**Read-only pull_request workflows.** `graphql-diff.yml`, `code-lint-and-prettify.yml`,
`lint-autofix.yml`, `openapi-diff.yml` and `workflow-lint.yml` run the PR's code (`composer`, `make`,
`docker`, super-linter, `bin/console`). They have no secret, no token-minting action, no
`contents: write` (at workflow or job level) and every `actions/checkout` sets
`persist-credentials: false`. Their only extra scope is `checks: write` for GraphQL Inspector.

- **Generated specs are a drift check.** `openapi-diff.yml` and `graphql-diff.yml` regenerate the
  OpenAPI and GraphQL specs and fail with `git diff --exit-code` when the committed
  `.github/openapi-spec/spec.yaml` or `.github/graphql-spec/spec` differs. They also fail unless the
  spec is exactly one tracked regular file (mode 100644, so a deleted or symlinked spec is caught) and
  neither the file nor a parent directory is a symlink. The developer runs
  `make generate-openapi-spec` or `make generate-graphql-spec` locally and commits the result;
  no bot pushes it.
- **Lint fixes are a patch.** `code-lint-and-prettify.yml` only validates: its blocking `lint` job
  fails on a finding and never fixes or uploads anything. `lint-autofix.yml` runs only for a pull
  request that carries the `lint-autofix` label, is not a required check and uploads the fixes as
  the `lint-fixes-patch` artifact (a zip holding `lint-fixes.patch`). The developer downloads and
  extracts the artifact and runs `git apply lint-fixes.patch` in the branch. `scripts/validate-lint-patch.sh <patch-file> <repo-dir>` can check a downloaded patch
  first: it accepts only a git diff that modifies the content of existing regular files and
  rejects mode changes, symlinks, renames, copies, new and deleted files, paths under `.git` or
  `.github/workflows/`, absolute paths and `..`, and finally runs `git apply --check`.

**Workflow hardening gate.** `workflow-lint.yml` (job `workflow-lint`) runs on every pull request
to `main` and every push to `main`, with no path filter, so it can be a required check. It runs
[actionlint](https://github.com/rhysd/actionlint) and [zizmor](https://github.com/zizmorcore/zizmor)
(`--min-severity medium`) through `bash scripts/lint-workflows.sh`, which `make lint-workflows` also
runs, with the same pinned versions locally and in CI. A finding fails the job; there are no ignore
comments and no config ignores, so fix the cause. Every workflow also declares top-level
least-privilege `permissions:`, a `concurrency:` group scoped to the workflow file
(`github.workflow_ref`) and `timeout-minutes` on every job. Pull-request runs share a group per
pull request, so a newer push cancels the superseded run, except in `memory-tests.yml`, which sets
`cancel-in-progress: false` so a long soak run is never cut short. Every other event (a push to
`main`, a schedule, a manual run) gets its own group from `github.run_id`, so it is never cancelled
or replaced while pending. Only `autorelease.yml` and `publish-poc-images.yml` keep a fixed group,
to run one release or one image publication at a time.

**Pinning gate (supply chain).** `scripts/workflow-lint/check-pinning.py` runs at the end of
`scripts/lint-workflows.sh`, so `make lint-workflows` and the `Workflow lint` job both enforce it, and
any finding fails the run with an `::error file=...,line=...::` annotation. It has no ignore mechanism.
Every `uses:` in `.github/workflows` and `.github/actions` must be a local `./` path, a
`docker://image@sha256:<64 hex>` reference or `owner/repo[/path]@<40-hex commit SHA>` followed by a
version comment such as `# v4.4.0`; a tag or branch is rejected even for official actions. Every
`image:` of a `docker-compose*.yml` file (the default of a `${VAR:-default}` reference included), every
Dockerfile `FROM` (a reference to an earlier build stage excepted), and every `*_IMAGE` default of the
`Makefile` and `scripts/*.sh` (a default `${X_IMAGE:-...}` or a plain assignment such as
`export X_IMAGE=...`) must be `name:tag@sha256:<64 hex>`, never `:latest`. An image reference that
still holds a `$` after its `${VAR:-default}` parts are resolved (for example `${IMG:?msg}` or `${IMG}`)
is rejected as unresolvable. The job `container` (a string or a mapping with `image`) and every
`services.<name>.image` of a workflow are checked the same way, so an expression such as
`${{ matrix.image }}` is rejected as unresolvable. The checks are schema-aware: `uses` is read only at
`jobs.<id>.uses`, `jobs.<id>.steps[*].uses` and `runs.steps[*].uses` of a composite action, the `runs.image` of a Docker
action only when it is a `docker://` reference (a local `Dockerfile` path is exempt), and an
image only at `services.<name>.image` of a compose file, so an `env: {uses: ...}` or a
`labels: {image: ...}` entry is not mistaken for a reference. A mapping that repeats an explicit key (two `image:` keys of
one service, for example) is rejected, because GitHub Actions and Compose reject it and the later key
would escape the checks. The image and `:latest` scan of a workflow and of a local action is YAML-aware: it parses the file
and judges every scalar value, so a YAML comment never counts. A `run` value and `scripts/*.sh` are shell text: backslash
continuations are joined, quotes carry across lines (a here-document that an unquoted `<<` opens is data and its body is
checked with its backslash-newlines joined, and under a quoted delimiter again from each later line on, since a shell reading it may join them or end a comment there, until its delimiter after quote removal; a `<<` inside `((...))` is a shift; a `$(`
inside double quotes is shell code again, where a word and so a comment can start), image assignments count only where the name stands outside quotes, image defaults count in any quotes, since single-quoted text can be the program of a child shell, and a `#` starts a comment only at a word start outside quotes (an
escaped space does not), so `run: 'echo ready # was redis:latest'` passes while `run: echo x; docker run alpine:latest` and a
`redis:\` continued by `latest` fail. Every other value is checked as decoded, so `FOO: redis:latest` and
`HINT: 'default # redis:latest'` fail; a scalar is judged once for each role it is used in, through aliases
and merge keys too. In the `Makefile` an odd number of trailing backslashes continues a line as Make does; a recipe (tab first)
is then shell text, judged by the same shell rules, once Make strips its `@`, `-` and `+` prefixes and turns `$$` into `$`, so a recipe comment still ends at its physical line, and any other line ends at the first `#` that no backslash escapes.
The clone check is an allowlist and fails closed: it does not parse the shell. Every `clone` word in run text, including comments,
here-documents, quoted strings and substitutions, must belong to a canonical command
`git clone [--depth N|--depth=N] [--single-branch] [--no-tags] [--quiet|-q] (--branch TAG|--branch=TAG|-b TAG) https://<url> [<dir>]`.
There is exactly one branch option and the tag is a literal version (`v0.3.0`, `2.2.4`). The command has no quotes, variables,
substitutions (it also is not inside one), `$'...'` or `$"..."` quoting or redirections, and it ends at the end of the line or at
`&&`, `||`, `;` or `|`. A backslash continuation that splits the word `clone` is a finding too, and so is any logical line that holds the word `git` together with `$'` or `$"`, even without a `clone` word, because such quoting can spell it. Anything else is a finding:
`git -C dir clone`, `git "clone"`, an abbreviated `--bran`, a branch name, a variable tag and a comment such as `# see git clone docs`.
The two Bats plugins are cloned at literal tags and the step fails unless the commit equals the pinned SHA.
Scripts never let an environment variable override a pin: the gate rejects a `${X_IMAGE:-default}` (also `:=`, `=`, `-`) in
`scripts/*.sh`, and the pins are fixed constants (`readonly OPENAPI_DIFF_IMAGE=...` in
`scripts/openapi-diff.sh`, `readonly SCHEMATHESIS_IMAGE=...` in `scripts/schemathesis-validate.sh`).
Dependabot refreshes only the action pins and the Dockerfile and compose image pins. These pins are
bumped by hand, digest and tag together: `OPENAPI_DIFF_IMAGE` in `scripts/openapi-diff.sh`,
`SCHEMATHESIS_IMAGE` in `scripts/schemathesis-validate.sh` (the `Makefile` passes none of them), the
two Bats plugin clone pins in `bats-tests.yml` and the devcontainer base image in
`.devcontainer/devcontainer.json`. The `docker://openapitools/openapi-diff` reference in
`.github/workflows/openapi-diff.yml` is bumped together with `OPENAPI_DIFF_IMAGE`; Dependabot does not
update `docker://` actions. YAML is parsed with PyYAML, so quoted keys, `uses :`
and flow mappings are seen; `scripts/lint-workflows.sh` installs PyYAML, pinned by hash in
`scripts/workflow-lint/pinning-requirements.txt`, into the same throw-away virtual environment as
zizmor and runs the gate with that Python. The gate fails closed: it exits 1 when PyYAML is missing,
when the root is not a directory or holds no `.github/workflows/*.yml|*.yaml` file, and when a YAML
file cannot be parsed (reported at the line where the parser stopped). Dependabot keeps its pins fresh
every week through the `github-actions`, `docker` (`/`, `docker/spectral`, `tests/Load`) and
`docker-compose` ecosystems of `.github/dependabot.yml`; it rewrites the SHA, the digest and the
version comment together.
`tests/CLI/bats/workflow_pinning_tests.bats` seeds each violation in a temporary tree and proves the
gate fails, and that zizmor fails on a seeded unpinned third-party action.

**The gate runs the pull request's own copy.** A pull request can edit `workflow-lint.yml`,
`scripts/lint-workflows.sh` or the pinned requirements and so weaken the gate that checks it. There
is no trusted alternative without `pull_request_target` or `workflow_run`, which this repository
does not use. `.github/CODEOWNERS` therefore lists `/.github/workflows/`, `/scripts/lint-workflows.sh`
and `/scripts/workflow-lint/`, and the gate is only trustworthy when an administrator enables
"Require review from Code Owners" in the branch protection of `main` and adds `Workflow lint` as a
required check.

### What the checker enforces

`scripts/check-workflow-secret-isolation.php` keeps its `workflow_run` rules as a guard even though
no `workflow_run` workflow exists today: if one is ever added, the rules below apply to it.

**The primary guarantee is not the checker.** A `workflow_run` workflow always comes from the
default branch, so it is reviewed like any other change to that branch (CODEOWNERS and the
approved-config-change label). The checker is a defence-in-depth denylist that catches common
mistakes in such a review. It cannot prove that a run block is safe: indirect execution, for
example a command that spawns a shell through another tool, can slip past a denylist. Reviewers of
`workflow_run` changes must still read the run blocks.

`scripts/check-workflow-secret-isolation.php` (`make check-workflow-secret-isolation`, part of
`make ci`) fails when:

- a `pull_request` or `pull_request_target` workflow has no top-level `permissions:` block,
  grants `contents: write` or `write-all`, references a privileged secret (`secrets.NAME` or
  `secrets['NAME']`, case-insensitive, also in workflow-level `env`) or a token-minting action,
  or has an `actions/checkout` (matched case-insensitively, so `Actions/Checkout@v4` counts) without
  `persist-credentials: false`. Any other access to
  `secrets` is rejected too, because the checker cannot see which secret it reads
  (`toJSON(secrets)`, `secrets[matrix.x]`, `secrets: inherit`), also when the expression hides
  it behind a quoted `}}` (`${{ format('}}{0}', toJSON(secrets)) }}`); the word inside a single-quoted
  string literal (`github.ref_name == 'secrets'`) is not an access. Explicit non-privileged literal
  names such as `secrets.CODECOV_TOKEN` and `secrets.GITHUB_TOKEN` stay allowed;
- a `workflow_run` workflow has a checkout without `persist-credentials: false` or a job that
  runs untrusted code: super-linter, setup-node, setup-php, `make`, `composer`, `npm`, `docker`,
  `php`, an interpreter or launcher (`bash`, `sh`, `python`, `node`, `xargs`, `awk`, `env`,
  `eval`, `exec`, `find -exec`, ...) on anything, a `./` path, `scripts/`, `bin/`, `vendor/`, any
  path with `..`, a local action (`uses: ./...`), an absolute interpreter path such as
  `/bin/bash ci.sh` or `/usr/bin/env python x` (the basename counts), or a `shell:` (step level or
  inherited from `defaults.run.shell` at job or workflow level) that is not one of the built-in
  names `bash`, `sh`, `pwsh`, `powershell`, `python`, `cmd` (`bash ci.sh {0}` is rejected).
  Quoting is removed as the shell removes it, in two separate ways. An opening quote is removed
  only at a command position (line start or after `;`, `&`, `|`, `(`, `)` or a backtick) or before an
  absolute path (`sudo "/bin/bash" ci.sh` still counts), and a whole quoted interpreter or
  untrusted command name is unquoted only in an executable position: at a command position, after
  a shell keyword there (`then`, `else`, `elif`, `do`, `if`, `while`, `until`, `!`, `{`)
  or after a launcher there (`sudo`, `env`, `exec`, `command`, `nohup`, `time`, `xargs`, `nice`,
  `timeout`, `stdbuf`). Of a launcher's arguments only options (`-E`, `-n`, `--signal=KILL`)
  with at most one unquoted value each (`-u root`, `-n 5`), numbers (`10s`) and `NAME=value`
  assignments are skipped; the first other unquoted word is the command itself, so a later
  quoted word is only its argument. An option without a value that is followed by the command
  (`sudo -E grep 'bash' f`) is read as taking it as its value, so that case is rejected.
  `sudo "bash" ci.sh`, `sudo -u root "bash" ci.sh`, `timeout -s KILL 10 "bash" ci.sh`,
  `env "sh" x.sh`, `nice -n 5 "bash" ci.sh` and
  `if true; then "bash" ci.sh; fi` and a case arm (`y) "bash" ci.sh;;`) count, while `echo "make a backup"`, `grep 'bash' README.md`
  and `nice -n 5 grep 'bash' README.md` are not commands. Quotes and backslashes inside a word are always removed, so `/bin/ba"sh" ci.sh` and
  `ba\sh ci.sh` count as `bash ci.sh`. The launcher pattern is atomic and unambiguous, so a long run of options cannot exhaust the PCRE backtracking limit; should any regular expression of the checker still fail, it throws and the file is reported as `check failed: ...` (non-zero exit), never as an empty text that passes. Text printed by `echo` or `printf` is also checked for
  `..` and `find -exec` only after the printed argument is masked, so `echo "parent path: ../"`
  is not a traversal, while a substitution inside it (`echo "$(cat ../x)"`) still is. A quoted argument of `echo` or `printf` is only
  printed (`echo "please make a backup"`), unless it holds `$(` or a backtick; an `echo` inside
  another quoted string (`echo "echo '$(make build)'"`) is not a printing command. A
  checkout whose `path` is `trusted` or below it must use no `repository` (or
  `${{ github.repository }}`) and no `ref` (or exactly
  `${{ github.event.repository.default_branch }}`), so `trusted/` can only hold the default branch;
- any run block of any workflow mentions `$GITHUB_ENV` and also references a secret expression
  (`secrets.`, `secrets[`, a bare `secrets` context such as `toJSON(secrets)`, a whole `github`, `steps` or `needs` context such as `toJSON(github)` (it holds `github.token`), a whole `env` context such as `toJSON(env)` while an env alias holds a secret, `github.token`, `github['token']`, `outputs.token`) or an alias: an env
  variable bound at workflow, job or step level to such an expression and used as `$NAME`,
  `${NAME}` or `env.NAME`; inside an `env:` value only `${{ env.NAME }}` is an alias, because
  GitHub does not expand a literal `$NAME` there, and only the `${{ }}` expressions of an env
  value are scanned for secrets, so a literal `secrets.example` is not a secret. A string literal
  inside an expression is blanked before the secret expression and the `env.NAME` references are
  matched, so `${{ 'secrets.example' }}` and `${{ 'env.NAME' }}` are no reference while
  `secrets['EXAMPLE']` and `env['NAME']` still are. In a run block a secret expression and an
  `env.NAME` alias also count only inside `${{ }}`, so `echo STATUS=docs.secrets.example >> "$GITHUB_ENV"`
  is not a leak, while the shell aliases (`$NAME`, `${NAME}`) are matched in the whole run block,
  since a literal such as `${{ '$NAME' }}` is rendered into the shell text. Aliases are resolved across scopes until nothing changes (a variable
  defined from `env.X` where X is an alias is an alias too), and a non-secret value in an inner
  scope overrides an outer alias of the same name. The whole block is inspected, so heredocs and `{ ...; } >> "$GITHUB_ENV"`
  groups are covered;
- a workflow file parses to no mapping (comments only, empty or a scalar): it is reported as
  `<file>: check failed: workflow does not contain a mapping` with a non-zero exit, and the other
  files are still checked;
- the workflows directory is missing or has no workflow files (fail closed).

Rule notes (#478):

- A privileged secret name counts only inside a parsed `${{ }}` body (any field: `with`, `env`,
  `run`, `if`), so a step `name:` that mentions `secrets.GPG_PASSPHRASE` is no read; a token
  action is matched separately against the `uses` values.
- `bash "$PWD/trusted/ci.sh"` is trusted after a verified checkout exactly as `bash trusted/ci.sh`:
  both use the one workspace-root spelling list (`WorkflowTrustedPathInspector::WORKSPACE_ROOT`),
  and a `..` component or missing proof still fails.
- Any secret alias named in run text counts as a possible expansion, including inside single
  quotes, because heredocs, `eval` and `sh -c` re-evaluate quoted text.

The only path a `workflow_run` job may execute is inside `trusted/` (for example
`bash trusted/scripts/validate-lint-patch.sh` or `bash ./trusted/scripts/...`). That directory holds the default branch's copy,
not the PR's files. The trusted token ends at whitespace, quotes and the shell separators ; & | ( ) and the backtick, so chaining
another command after it is still checked. A path containing `..` is never accepted.

A `trusted/` path (a run step or a `uses: ./trusted/...` action) is accepted only when the same job
proves that `trusted/` holds the default branch: an earlier `actions/checkout` (the action identity
before `@` must equal `actions/checkout`, compared case-insensitively, so `evil/actions/checkout-lookalike` is just another action) with `path: trusted`
and the default-branch origin above; the checkout `path` must be exactly the trusted root (a
checkout into `trusted/sub` gives no proof). When another checkout ran before it (the PR head at the
workspace root can ship its own `trusted/`), a step between them must fail on an existing path
(`if [ -e trusted ] || [ -L trusted ]; then ...; exit 1; fi`). A later checkout or action that
writes to `trusted/` (for example `download-artifact` with `path: trusted`) removes the proof, and
so does a run step that names the trusted path other than as the argument of an interpreter
(`cp evil.sh trusted/ci.sh`, `rm -rf trusted`; `bash trusted/scripts/x.sh` and
`bash -e trusted/scripts/x.sh` are fine; only the value-less flags `-e`, `-u`, `-x` and `-v`, also
combined, may come before the script, so `node -r trusted/x.js evil.js` and
`node --require trusted/x.js evil.js` are untrusted). The workspace root before `trusted` may be
spelled `./`, `$PWD/`, `${PWD}/`, `~+/`, `$GITHUB_WORKSPACE/`, `${GITHUB_WORKSPACE}/` or
`${{ github.workspace }}/`, also inside quotes, and every spelling counts as a reference to the
trusted path (`cp evil.sh "$PWD/trusted/ci.sh"`). The step
that writes into `trusted/` gets no proof for itself either, so `cp evil.sh trusted/ci.sh; bash
trusted/ci.sh` in one step is rejected. The
reservation step must start (comments aside) with the fixed guard
`if [ -e trusted ] || [ -L trusted ]; then [echo "..."]; exit 1; fi`; the guard text inside a
comment, an `echo` or a quoted string does not count, and the guard must be the whole script:
only an optional final `;`, white space or comments may follow `fi`, so `fi &`, `fi || true`
or a later command such as `mkdir trusted` gives no evidence (the step is then an ordinary step
that touches `trusted`). Its optional `echo` message may hold no backslash,
`$` or backtick, so an escaped quote cannot move `exit 1; fi` into the string, and a `;` or a
newline must separate the message, `exit 1` and `fi` (`echo "guard" exit 1` only prints).
Within each command only spaces and tabs may separate words, so a newline cannot split `exit`
from `1`.
The reservation step must run in the workspace root: a `working-directory` on the step or in
`defaults.run` of its job or workflow makes it check another directory (a job's
`defaults.run.working-directory` applies to `run` steps only, not to `uses` steps), so it gives no evidence,
unless the effective value is exactly `.` or `./`. The same holds for the step that executes from
`trusted/`: a relative `trusted/...` path resolves below another `working-directory` (`sub/trusted`),
so such a step gets no trusted proof. A checkout whose `path` is provably disjoint from `trusted/`
(a relative path such as `other`, with no `..`, `$` or `${{`, not the workspace root and not
starting with `trusted`) keeps the proof, but only while nothing untrusted can be in the workspace: after
a root checkout, an earlier disjoint checkout or any other step except the app-token action (a run
step, the reservation step included, may create `ln -s "$GITHUB_WORKSPACE" other`), the path could be a symlink to `trusted/`,
which actions/checkout follows, so that checkout removes the proof. Any other
checkout (the workspace root, `trusted/sub` or a path the checker cannot resolve) removes it too. A run step that only mentions a name starting with
`trusted` (`touch trusted-status.txt`, `trusted!x`, `trusted,x}.txt`, `{trusted}`) does not remove the proof. The proof is removed
when `trusted` is followed by `/`, the end of the script, white space, a shell operator or quote, a
glob (`trusted*`) or the start of a brace or `$` expansion, and also when `trusted` or
`trusted/...` is a member of a brace expansion with a comma (`{trusted,x}`, `{x,./trusted}`). A `#` inside a quoted string is not a comment, so the guard
`echo "Reserved path #1"; exit 1` still counts, while a commented-out guard does not.
The reservation and the trusted checkout count only under their own `if:` condition and
without `continue-on-error`: a step that executes from `trusted/` must have exactly the same
`if:` as the trusted checkout (and the reservation, when one is needed), and must not use
`always()`, `failure()` or `cancelled()`, so it never runs when either was skipped or failed. That condition may read only contexts
that cannot change between steps (`vars`, `inputs`, job-invariant `github` properties such as
`github.event.*`, `github.event_name`, `github.ref`, `github.sha`, `github.repository` and
`github.actor`, and `steps.<id>` of a step that ran before the evidence). The per-step properties
`github.action`, `github.action_path`, `github.action_ref`, `github.action_repository` and
`github.action_status` are not stable, and `github['...']` bracket access, an object filter
directly on the context (`steps.*.outputs.x`, `github.*`), and a whole context
such as `toJSON(github)` or `toJSON(steps)` are rejected (a filter below a stable property, such as
`github.event.workflow_run.pull_requests.*.number`, is allowed); a condition on `env`, `job` or `runner`, which `$GITHUB_ENV` or a
later step can change, gives no proof. Only pure functions are allowed (`contains`, `startsWith`,
`endsWith`, `format`, `join`, `toJSON`, `fromJSON`); `hashFiles()` reads the work
tree and status functions such as `success()` change after a failure, so they give no proof. Conditions are compared as text with white space removed outside string
literals only.
Without the proof, `trusted/` is treated like any other PR path.

The privileged names are the `PRIVILEGED_SECRETS` constant plus the token actions. A new
write-capable secret must be added to that constant, or the checker will not know it is
privileged.

The lint patch validator also rejects `/dev/null` headers and any file header whose old and new
paths differ.

### Accepted residual risk: CODECOV_TOKEN

`CODECOV_TOKEN` is deliberately not in `PRIVILEGED_SECRETS`. It is upload-only and is used in the
same job as the PR tests in `tests.yml`, so PR code could misuse it only to upload fake coverage
reports. The `codecov.yml` workflow is a separate post-merge run on pushes to `main` that uses the
token the same upload-only way. The token cannot write to the repository. This is an accepted
residual risk.

## Reporting Security Vulnerabilities

- Please disclose any security issues or vulnerabilities found to the maintainers privately through the [GitHub security system](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing/privately-reporting-a-security-vulnerability) and do not disclose them publicly until they have been addressed.

## Password Reset Security

The password reset functionality implements several security best practices:

### No User Enumeration

The password reset endpoint returns the same response regardless of whether the email exists in the system. This prevents attackers from discovering valid email addresses through the password reset flow.

### Rate Limiting

Password reset requests are rate-limited using Symfony's Rate Limiter component with a sliding window policy. Configuration:

- `PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS`: Maximum requests allowed (default: 1000)
- `PASSWORD_RESET_RATE_LIMIT_INTERVAL`: Time window (default: "1 hour")

Rate limiting is implemented via a decorator pattern (`RateLimitedRequestPasswordResetHandler`) in the Infrastructure layer.

### Token Security

- **Secure Generation**: Tokens are generated using `random_bytes()` for cryptographic security
- **Configurable Length**: Token length is configurable via `PASSWORD_RESET_TOKEN_LENGTH` (default: 32 characters)
- **Expiration**: Tokens expire after a configurable period via `PASSWORD_RESET_TOKEN_EXPIRATION_HOURS` (default: 1 hour)
- **One-Time Use**: Tokens are marked as used after successful password reset and cannot be reused

### Token Validation

Multiple validators ensure token integrity:

- `TokenExistenceValidator`: Ensures the token exists
- `TokenExpirationValidator`: Checks if the token has expired
- `TokenUsageValidator`: Verifies the token hasn't been used
- `UserTokenMatchValidator`: Confirms the token belongs to the correct user

### Email Confirmation Tokens at Rest

Email confirmation tokens are stored in Redis only as a SHA-256 digest, like the password reset
tokens in MongoDB. Reading the keys and values that `RedisTokenRepository` writes therefore never
yields a usable token. The guarantee covers those keys and values only. A Messenger transport that
runs on Redis holds the queued e-mail, link included (the `test` environment points `send-email` at
`REDIS_URL`; production uses `SEND_EMAIL_TRANSPORT_DSN`), so an RDB or AOF dump or a replica of a
Redis instance that also hosts such a queue can contain the raw token; see _In transit_ below.

- **Keys and value.** `RedisTokenRepository` writes `token-tokenValue-<sha256>` and `token-userID-<user id>`. The stored JSON document is built from an explicit field list (`tokenValue` holding the digest, `userID`, `timesSent`, `allowedToSendAfter`), so a field added to the entity later cannot leak into Redis by accident. The raw token appears in no key and no value.
- **Transient raw token.** `ConfirmationTokenFactory::create()` and `rotate()` generate the raw
  token with `random_bytes()` and pass it to the `ConfirmationToken` constructor, which keeps it in
  memory only (`getPlainToken()`, `null` on a token loaded from Redis).
  `ConfirmationEmailSendEventFactory` puts it in the `ConfirmationEmailSentEvent` (see _In transit_
  below), and the e-mail worker builds the confirmation link from it.
- **Lookup.** `TokenRepositoryInterface::find()` takes the raw token from the client and hashes it before the lookup. `findByHash()` takes a stored digest as is (the `UserConfirmedEvent` carries the digest, and its subscriber deletes the token by it).
- **Resend rotates the token.** A digest cannot be turned back into a link, so
  `ResendEmailProcessor` and `ResendEmailMutationResolver` ask `ConfirmationTokenFactory::rotate()`
  for a new token. The new token inherits the send count and the next allowed send time of the old
  one, so the resend throttling cannot be bypassed by rotation. Saving the new token removes the
  lookup key of the token it replaces, and `find()` resolves a raw token only while its digest is
  still the token stored under the user's ID key. A user therefore has one live confirmation token,
  the one saved last, even when two resends race, and an older link stops working.
- **In transit.** The raw token still travels in the `ConfirmationEmailSentEvent` payload
  (`tokenValue`) on the `domain-events` transport, from the request to the worker that sends the
  e-mail, and on the `failed-domain-events` transport if handling fails, until the message is
  retried. The rendered e-mail, whose confirmation link contains the raw token, then travels on the
  `send-email` transport, and on `failed-send-email` if sending fails. These queues therefore hold
  the raw token until the message is consumed. The token repository's keys and values never contain
  it, but a queue that runs on Redis does. Once a resend replaces the token, a queued message for
  the old token can no longer confirm the user. If the worker handles that message after the resend,
  it skips the e-mail; if the resend lands after the worker's token check, the e-mail is still sent,
  but its link no longer confirms the user.
- **Deployment note.** Tokens written before this change are keyed by their raw value and are no longer found. They expire after 24 hours, and affected users request a new e-mail with the resend operation.

## GraphQL Rate Limiting

`POST /api/graphql` cannot bypass an endpoint throttle (CWE-799, #315, #550, #553): every throttled mutation
consumes the same limiter, with the same key style, as its REST counterpart. Each distinct response name (an
alias, or the field name when unaliased) consumes its own limiter token; fields that the executor merges under
one response name are charged once. The table lists every mutation in
`ApiRateLimitGraphQlResolver::THROTTLED_MUTATIONS`; a unit test checks that each listed mutation exists in the
GraphQL schema and resolves to at least one limiter target.

| GraphQL mutation                                                                                                                           | Limiter (key)                                                                                                                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `signInUser`, `passkeySignInOptionsUser`                                                                                                   | `signin_ip` (`ip:<client IP>`) and `signin_email` (`email:<lower-cased email>`)                                                                       |
| `passkeySignInCompleteUser`                                                                                                                | `signin_ip` (`ip:<client IP>`)                                                                                                                        |
| `refreshTokenUser`                                                                                                                         | `refresh_token` (`ip:<client IP>`)                                                                                                                    |
| `completeTwoFactorUser`                                                                                                                    | `twofa_verification_ip` (`ip:<client IP>`) and `twofa_verification_user` (`user:<id of the pending session's user>`)                                  |
| `confirmPasswordResetUser`                                                                                                                 | `password_reset_confirm` (`ip:<client IP>`)                                                                                                           |
| `requestPasswordResetUser`                                                                                                                 | `password_reset_ip` (`ip:<client IP>`); the per-email `password_reset` limiter is applied by the handler decorator for both transports                |
| `confirmUser`, `confirmEmailChangeUser`, `cancelEmailChangeUser`                                                                           | `email_confirmation` (`ip:<client IP>`)                                                                                                               |
| `resendEmailToUser`                                                                                                                        | `resend_confirmation` (`ip:<client IP>`) and `resend_confirmation_target` (`user:<id>` taken from the IRI or bare `id`; omitted when `id` is missing) |
| `createUser`, `passkeySignUpOptionsUser`, `passkeySignUpCompleteUser`, `passkeyRegistrationOptionsUser`, `passkeyRegistrationCompleteUser` | `registration` (`ip:<client IP>`)                                                                                                                     |
| `updateUser`, `setPasswordUser`                                                                                                            | `user_update` (`user:<token subject>`)                                                                                                                |
| `deleteUser`                                                                                                                               | `user_delete` (`user:<token subject>`)                                                                                                                |
| `signOutUser` / `signOutAllUser`                                                                                                           | `signout` / `signout_all` (`user:<token subject>`)                                                                                                    |
| `removeAvatarUser`                                                                                                                         | `user_avatar` (`user:<token subject>`)                                                                                                                |
| `unlinkSocialIdentityUser`                                                                                                                 | `social_unlink` (`user:<token subject>`)                                                                                                              |
| `setupTwoFactorUser` / `confirmTwoFactorUser` / `disableTwoFactorUser`                                                                     | `twofa_setup` / `twofa_confirm` / `twofa_disable` (`user:<token subject>`)                                                                            |
| `regenerateRecoveryCodesUser`                                                                                                              | `recovery_codes` (`user:<token subject>`)                                                                                                             |

Per-user limiters apply only when the request carries a bearer token with a subject.

## Known Vulnerabilities

TBD

Learn more about [Performance and Optimization](performance.md).

### AWS SQS workload identity

Production health checks use the ECS task role through the AWS SDK credential
provider chain. They require only `sqs:GetQueueUrl` on the preprovisioned
health-check queue and never create infrastructure. Static LocalStack credentials
are restricted to development and test configurations. See
[SQS deployment configuration](advanced-configuration.md#sqs-credentials-in-aws)
for the coordinated migration and local setup requirements.

## Social provider linking

Linking a provider to a signed-in account is an account-takeover surface, so the flow is built around these rules:

- **Bound to the signed-in user.** `POST /api/social-identities/{provider}/link` requires a Bearer
  token, a recent sign-in (the same five-minute window as recovery-code regeneration) and, when
  two-factor authentication is on, a valid second-factor code (`StepUpAuthenticationValidator`, the
  same step-up as an e-mail change). The user id and the id of the starting session are stored in
  the single-use OAuth state, and the state is bound by hash to the `oauth_flow_binding` cookie of
  the browser that started the flow. A state started by one user cannot be completed in another
  browser, and the callback never trusts a user id taken from the request.
- **Bound to the starting session.** The callback refuses the link (`link_session_ended`) when the session that started it was signed out, signed out everywhere, expired or no longer exists, so a stolen flow cannot outlive the sign-in that began it.
- **Provider e-mail is not the proof of ownership.** The link attaches by provider account id, and
  ownership is already proven by the single-use state, the session binding and the step-up. The
  callback therefore fetches only the provider account id: it neither reads nor requires an e-mail,
  so a Facebook or X account without an e-mail and a GitHub account without a verified e-mail link
  like any other. The sign-in flow that attaches to an existing account **by e-mail** keeps
  requiring a verified e-mail.
- **The owner is told.** A successful link e-mails the account owner a "new sign-in method linked" notice (`oauth.social_identity_linked`), and a successful unlink e-mails a "sign-in method removed" notice (`oauth.social_identity_unlinked`), both in English and Ukrainian.
- **Only the owner reads a linked provider.** The GraphQL `socialIdentity(id)` item query and the `socialIdentities` list both require a token and resolve against the user of the access token, so another user's provider resolves to `null`.
- **A refused consent screen is a cancel, not an error.** A link callback without a `code` but with the provider's `error` ends in the frontend redirect with `social_link=cancelled` and `Cache-Control: no-store`.
- **No session from a link.** The callback of a link flow issues no access or refresh token and no cookie. It only redirects to the frontend with a result code.
- **No double binding.** A provider account already linked to another user, or a provider the user already has, is refused and changes nothing (backed by the unique indexes on `(provider, provider_id)` and `(user_id, provider)`). A concurrent link that loses the race on those indexes is mapped to the same refusal, never to a 500.
- **Last sign-in method is protected.** Unlinking is refused for an account that has no other linked provider, no registered passkey and no password its owner knows (`User::isPasswordKnown()`, which treats a not yet backfilled `hasPassword` as unknown, so it fails safe). The guard is re-checked after the delete and the identity is restored when two concurrent unlinks would leave no way to sign in.
- **Unlink sticks.** An explicit unlink is remembered in `social_identity_unlinks`. A later sign-in with the same provider account does not re-attach it by e-mail (`409 social_identity_unlinked`); only the signed-in user can link it again.
- **No pre-hijacking by e-mail.** Sign-in auto-links a verified provider e-mail only to an account
  whose e-mail is confirmed. An account that was registered but never confirmed is refused with
  `409 unconfirmed_account_link`: the provider is not linked and the account is not confirmed, so
  someone who pre-registers another person's e-mail with their own password cannot capture that
  person's later social sign-in (#468). Before signing in with the provider, the owner confirms the
  e-mail and resets the password. Confirmation alone is not enough, because the account may carry a
  password someone else chose; the reset replaces it and signs out every session. A reset alone does
  not confirm the account, so the sign-in stays refused until the e-mail is confirmed.
- **Rate limited per user.** `social_link_start` (REST) and `social_unlink` (GraphQL `unlinkSocialIdentityUser`) are keyed by the authenticated user id.
- **Audited.** Link and unlink publish `oauth.social_identity_linked` and `oauth.social_identity_unlinked` domain events; the log subscriber records them without any provider account id.
- **Private.** The listing exposes only `provider`, `createdAt` and `lastUsedAt` of the caller's own identities.

## Profile Changes and Re-authentication

Which proof a profile change needs (`updateUser`, `PATCH`/`PUT /api/users/{id}`, `setPasswordUser`):

- `initials`: the authenticated owner session only.
- `email`: a sign-in no older than 300 seconds (the sudo-mode window of recovery-code regeneration) and a valid
  second factor when 2FA is enabled; no password. The change is only _requested_. The account keeps the old address
  (sign-in and password reset keep using it) until a single-use token mailed to the **new** address is presented.
  The **old** address gets a notice with a cancel token and a second notice when the switch completes. Completing the
  switch revokes **all** sessions and refresh tokens of the account (the confirm call is public and has no session of
  its own) and publishes `AllSessionsRevoked` with reason `email_change`: the e-mail is a recovery identifier and an
  attacker may hold a session. Tokens are
  stored as SHA-256 hashes and expire after 24 hours.
- `newPassword`: the current password, as before. An account whose password its owner does not know
  (`hasPassword: false`, created by social sign-in) is rejected here.
- first password (`setPasswordUser`): allowed only while `hasPassword` is `false`, with a recent sign-in and the second
  factor when enabled. It sends the "password changed" e-mail and revokes the other sessions.
- A current password that is sent is always verified.

GraphQL `updateUser` and `setPasswordUser` are covered by the `user_update` rate limiter (per user), and the token
operations by `email_confirmation` (per IP).

### Confirming and cancelling an e-mail change are public, token-only operations

`confirmEmailChangeUser` and `cancelEmailChangeUser` need no bearer token on purpose. The links are opened from a
mailbox, often on another device or in a browser that holds no session, and the cancel link exists precisely for the
legitimate owner of the **old** address when the account itself may be in the hands of someone else. The 256-bit random
token is the proof: it is mailed to the address it concerns, stored only as a SHA-256 hash, expires after 24 hours and is
consumed atomically (find-and-delete), so it works once even under concurrent calls. Requesting a new change replaces
the pending one, and the confirm and cancel tokens belong to the same request, so using either invalidates both. Both
operations are throttled per IP by the `email_confirmation` limiter.
