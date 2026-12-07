# Onboarding

Welcome to **VilnaCRM**!

We’re excited to have you join us as a new back-end contributor. This document will help you set up your development environment, understand our project architecture and tech stack, and familiarize yourself with our coding standards and processes.

VilnaCRM is an open-source CRM system developed by a Ukrainian team to automate sales for small and medium-sized businesses. The landing page's primary audience includes business owners and sales managers, while the CRM system targets sales departments, accountants, IT specialists, and management teams.

This onboarding document aims to help new interns, trainees, and contributors quickly learn and contribute effectively to our backend codebase.

---

## Table of Contents

1. [Development Environment & Setup](#development-environment--setup)
2. [Project Architecture & Tech Stack](#project-architecture--tech-stack)
3. [Coding Standards & Best Practices](#coding-standards--best-practices)
4. [Testing & QA](#testing--qa)
5. [Continuous Integration & Deployment](#continuous-integration--deployment)
6. [Useful Resources & References](#useful-resources--references)
7. [Mentoring & Support](#mentoring--support)
8. [Next Steps](#next-steps)

---

## Development Environment & Setup

### Operating System Requirements

- **Ubuntu** or **macOS** (Unix-based, CI-tested)
- **Docker and docker compose** required
- **No Windows/WSL** or proprietary tools (not supported)

### IDE Recommendations

- We recommend using **PHPStorm** with AI Assistant or **Cursor AI**. If you are a student, you can obtain a student license for free.

Also, please install the [Coderabbit AI Plugin](https://www.coderabbit.ai/blog/www.coderabbit.ai/blog/ai-code-reviews-vscode-cursor-windsurf) into your IDE.

### Cloning Repositories & Installing Dependencies

1. Navigate to the [VilnaCRM User Service repository](https://github.com/VilnaCRM-Org/user-service).
2. Follow the “Minimal Installation” instructions in the repository’s README.
3. Once the repository is cloned locally, run service:
   ```bash
   make start
   ```

### AI Planning Tooling

- For local BMALPH setup, run `make bmalph-codex` or `make bmalph-claude` from the repository root.
- Use `make bmalph-init BMALPH_PLATFORM=codex BMALPH_DRY_RUN=true` to preview BMALPH initialization without changing tracked files.
- Run `make bmalph-setup` after previewing to write the BMALPH assets locally
  and configure canonical planning artifacts under `specs/`.
- The current `bmalph implement` release discovers transition artifacts from
  fixed paths. Use `docs/planning` for the active committed transition mirror,
  or run `BMALPH_ACTIVE_SPEC_BUNDLE=<bundle-dir> make bmalph-setup` to prepare
  `_bmad-output/planning-artifacts` from `specs/<bundle-dir>`.
- If you run `bmalph upgrade --force` directly later, rerun `make bmalph-setup`
  to restore this repository's BMAD planning path defaults.
- When you want a specs-first planning bundle from a short feature prompt, use the `bmad-autonomous-planning` skill after BMALPH assets are initialized locally.
- For LLM-powered modules, prompt workflows, or provider integrations, read `.claude/skills/clean-architecture-llm/SKILL.md` before implementation so ports, adapters, prompts, and tests stay provider-agnostic.

### Version Control Configuration

- We use **Git** with a standard **branching strategy** (e.g., feature branches, main/master as the production branch).
- Please adhere to our **commit message conventions** specified [in our CONTRIBUTING.md file](https://github.com/VilnaCRM-Org/user-service/blob/main/CONTRIBUTING.md).

---

## Project Architecture & Tech Stack

### Frameworks & Libraries

- We mainly use **Symfony** with **API Platform**.

### Folder Structure & Key Components

Our backend code is loosely based on the principles outlined in [php-ddd-example](https://github.com/CodelyTV/php-ddd-example).

### Code Style Approach

In general, we use **PSR-12**. Check the specific repository’s documentation.

### Modern PHP Stack

- **Symfony** + **API Platform** are our primary tools.
- We have **CI checks** to ensure high code quality (security checks, style fixing, static linters, DeepScan, Snyk, and more).
- Configured testing tools include **PHPUnit** and **Behat**.
- The service is based on [php service template](https://github.com/VilnaCRM-Org/php-service-template).

---

## Coding Standards & Best Practices

### Style Guidelines

- We use **PHP CS Fixer**, **PHPInsights**, **Psalm** and other tools. Always check CI rules and run:
  ```bash
    make phpcsfixer
    make psalm
    make phpinsights
  ```
  for instructions on how to fix code style automatically.
- To verify the committed code exactly as CI does, without changing any file, run the check-only targets:
  ```bash
    make phpcsfixer-check
    make phpinsights-ci
  ```

### Component Organization & Reusability

- Refer to patterns in [refactoring.guru](https://refactoring.guru). Reuse components whenever possible.

### State Management

- Currently, we are using different databases such as MariaDB and MongoDB.

### Security & Performance

- Always be mindful of **lazy loading**, **load testing**, and other performance optimizations.
- Handle sensitive data on the **server-side** where possible; limit client exposure.
- CI checks in GitHub will flag potential security issues.

---

## Testing & QA

### Testing Tools

- **PHPUnit** for unit tests.
- **Behat** for acceptance tests.
- **API Platform [ApiTestCase](https://api-platform.com/docs/symfony/testing/#writing-functional-tests)** for integration testing (where applicable).

### Best Practices for Writing Tests

- Keep tests **short**, **focused**, and **descriptive**.
- Use descriptive test names.
- Mock dependencies where necessary to keep tests deterministic.

### Running & Interpreting Tests

- Run your tests locally before pushing any changes:
  ```bash
  make all-tests
  make infection
  ```
- Check the terminal output or CI logs for errors or coverage summaries.

---

## Continuous Integration & Deployment

We use **GitHub Actions** with a variety of checks (17 CI checks, specifically), including:

1. **CLI testing / Bats Tests**
2. **GraphQL spec backward compatibility / Openapi-diff**
3. **Static analysis / lint**
4. **Unit and Integration testing / PHPUnit** (Unit suite must reach 100% line coverage; `codecov.yml` requires 100% project and patch coverage)
5. **Code coverage / codecov**
6. **Architecture static analysis tool / Deptrac**
7. **Static checks / symfony-checks**
8. **Code quality / PHP Insights checks**
9. **Static code analysis / Psalm**
10. **AI code review / Coderabbit**
11. **E2E testing / Behat**
12. **Load testing / K6**
13. **Mutation testing / Infection**
14. **REST API backward compatibility / openapi-diff**
15. **Security / Snyk**
16. **Static analysis for load tests / eslint**
17. **Workflow lint / actionlint + zizmor** (`make lint-workflows`)

Additionally, we use:

- **Local AI review loop** (`make ai-review-loop`) for fast feedback after `make ci`.
  The local reviewer checks FR/NFR coverage, system design tradeoffs, design
  pattern fit, code smells, and repository architecture rules.
  Codex reads the repository reviewer prompt directly; Claude keeps `/review`
  and receives the same policy through the loop.
- **BMAD FR/NFR review gate** (`BMAD_REVIEW_SPEC_PATH=specs/my-bundle make bmad-fr-nfr-review-gate`) for implemented work with BMAD specs, expanded quality scoring, and whole-codebase impact analysis.
- **Lint autofix** (opt-in): the required `lint` check validates the changed YAML, Markdown, `.env` and
  JavaScript files with Super-Linter and blocks the pull request on a finding; it never fixes or
  pushes anything. The generated specs under `.github/openapi-spec/` and `.github/graphql-spec/`
  and the K6 scripts under `tests/Load/` (gated by the ESLint workflow) are excluded. To get the Prettier fixes as a patch, add the `lint-autofix`
  label to the pull request, download the `lint-fixes-patch` artifact (a zip) of the `Lint autofix` run, extract it to get
  `lint-fixes.patch`, apply it in your branch with `git apply lint-fixes.patch`, then commit the result. No bot commits to your branch (see
  [CI credential isolation](security.md#ci-credential-isolation)). The `Lint autofix` workflow is not a required check.
- **Generated specs** (blocking drift check): `openapi-diff` and `GraphQL spec backward comparability` regenerate the OpenAPI and GraphQL specs and fail when the committed
  `.github/openapi-spec/spec.yaml` or `.github/graphql-spec/spec` differs. After an API change run `make generate-openapi-spec` and
  `make generate-graphql-spec` locally and commit the result; the make targets produce the same bytes as CI.
- **Workflow lint**: every pull request to `main` and every push to `main` runs actionlint and zizmor (`--min-severity medium`) over `.github/workflows/`. It blocks merging only once an administrator adds `Workflow lint` as a required check
  (see [CI credential isolation](security.md#ci-credential-isolation)). Run
  `make lint-workflows` locally before pushing a workflow change. A finding fails the job; fix the cause, there are no ignore comments.
  The same run enforces the pinning gate (`scripts/workflow-lint/check-pinning.py`): a remote action (`owner/repo@...`) uses a
  full-length commit SHA with a version comment (for example `# vX.Y.Z`); local `./` actions and digest-pinned `docker://` actions
  are allowed; every container image is `name:tag@sha256:<digest>`; every `clone` in run text, comments and here-documents included, belongs to a canonical `git clone` with options in any order: exactly one of `--branch <tag>`, `--branch=<tag>` or `-b <tag>` (a literal version tag), optional `--depth N` or `--depth=N`,
  `--single-branch`, `--no-tags`, `--quiet` or `-q`, then an `https://` URL and an optional directory, with no quotes, variables, substitutions or ANSI-C quoting; a mapping that repeats a key is rejected.
  Dependabot refreshes the action pins and the Dockerfile and compose image pins weekly (`github-actions`, `docker`, `docker-compose`).
  Bumped by hand, digest and tag (or tag and SHA) together: `OPENAPI_DIFF_IMAGE` in `scripts/openapi-diff.sh`, `SCHEMATHESIS_IMAGE` in
  `scripts/schemathesis-validate.sh`, the two Bats plugin clone pins in `bats-tests.yml` and the devcontainer base image in
  `.devcontainer/devcontainer.json`. The `docker://openapitools/openapi-diff` action in `.github/workflows/openapi-diff.yml`
  is bumped together with `OPENAPI_DIFF_IMAGE` (Dependabot does not update `docker://` actions).
  Every workflow also needs top-level `permissions:`, a `concurrency:` group and `timeout-minutes` on every job
  (`tests/CLI/bats/workflow_hardening_tests.bats`).
- **CodeRabbit** for code reviews and AI suggestions (final external check).
- **Snyk** for security scanning.

### Code Reviews & Approvals

- Before marking a PR ready, run `make ci` and then `make ai-review-loop`.
- For draft PRs with BMAD specs, run `BMAD_REVIEW_SPEC_PATH=specs/my-bundle make bmad-fr-nfr-review-gate` to surface and resolve every score below 5/5, including expanded quality and whole-codebase impact scores. After marking the PR ready, rerun the same gate for final `STATUS: PASS`; final completion still requires a non-draft PR.
- All PRs require approval from **@kravalg** and **coderabbit ai** before merging.

---

## Useful Resources & References

- **PHP Service Template**: [GitHub - php-service-template](https://github.com/VilnaCRM-Org/php-service-template)
- **Figma** (UI/UX designs): [VilnaCRM Figma Project](https://www.figma.com/design/cbyqPMtiPNJGIIQH9eKZ9Y/VilnaCRM?node-id=19-965&t=WaLtNPlYvfpvAIJz-1)
- **Architecture & Best Practices**: [php-ddd-example](https://github.com/CodelyTV/php-ddd-example)
- **User Flow**: [miro board](https://miro.com/app/board/uXjVPQ3J5kI=/)
- **C4 diagram**: [miro board](https://miro.com/app/board/uXjVPRE64mI=/)
- **User Service**: [GitHub - website](https://github.com/VilnaCRM-Org/user-service) and its [Wiki](https://github.com/VilnaCRM-Org/user-service/wiki)
- **Core Service**: [GitHub - core service](https://github.com/VilnaCRM-Org/core-service)
- **Pull Requests**: [How to work with Pull Requests](https://github.com/VilnaCRM-Org/docs/wiki/Pull-Requests,-CI-Pipelines,-and-Review-Process)

### Recommended Online Courses & Tutorials

- **Symfony Official Documentation**: [symfony](https://symfony.com/)
- **API Platform Official Documentation**: [api-platform.com](https://api-platform.com/)
- **Behat Official Documentation**: [behat.org](https://docs.behat.org/en/latest/)

### Coding Challenge Platforms

- [LeetCode](https://leetcode.com/)
- [HackerRank](https://www.hackerrank.com/)
- [Codewars](https://www.codewars.com/)

---

## Mentoring & Support

If you need help, reach out:

- **Slack** is our main communication channel. Join the **backend** chat for quick questions and collaboration.
- You can also schedule **1:1 sessions** with your assigned mentor or the Backend Lead.
- Key contact: **@kravalg** (Solutions Architect).

---

## Next Steps

Please read [day to day workflow](https://github.com/VilnaCRM-Org/docs/wiki/Daily-Work-Guide)

Congratulations on taking the first step in your VilnaCRM journey

We appreciate your time and effort to learn our processes, and we are here to support you.

Start exploring the repositories, experiment with small fixes or features, and don’t hesitate to ask questions in Slack.

**Thank you for joining the VilnaCRM team, and we look forward to building great software together!**
