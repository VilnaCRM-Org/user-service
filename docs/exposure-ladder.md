# Rehearsal of the exposure ladder

How the flag `user-service.k8s-exposure` is raised and lowered in the test environment (S14.12, issue 573). It needs the service, the flag relay and a caller in test, so it was not run on a cluster yet. The answers of the relay in the steps below were checked on 2026-12-25 with the relay image of `docker-compose.yml` and 1,000 keys.

## Who decides

The **callers** read the flag, not the service: a caller (the API gateway or the frontend) asks the relay with the attributes of its user and calls the Kubernetes route only when the answer is `true`. The service answers everybody who reaches it, so the flag is no access control.

The flag is in `deploy/flags/test.yaml`. It is off by default, and the cohort `qa` gets it. The steps are the QA cohort, then 1, 5, 25, 50 and 100 %.

## Before the rehearsal

1. The relay answers in test, and a caller evaluates the flag with a stable `targetingKey` for each user. Without a stable key a user changes sides between two requests.
2. The last full sync of the Application `user-service-test` (not one of selected resources) is `Succeeded`, so its gate Jobs passed, and no alert of `user-service` fires. When an earlier sync of the same release failed or was cancelled, only a sync that started after the Jobs of that one were gone (one hour) counts ([Names of the hook Jobs](operations.md#names-of-the-hook-jobs)).
3. Prepare one account in the cohort `qa` and one outside it.

## Steps

Each step is one pull request that changes `deploy/flags/test.yaml`. `make flags-lint` must pass, and the relay reads the file from `main` every 30 seconds (the setting of the add-on `flags`).

The default rule stays off in every step, as the lint demands. The share is a `scheduledRollout` beside it, with a date in the past, and each step replaces the entry of the step before:

```yaml
  scheduledRollout:
    - date: 2026-12-24T09:00:00Z
      defaultRule:
        percentage: {enabled: 1, disabled: 99}
```

| Step | Change | Must be seen |
| --- | --- | --- |
| 1 QA | nothing, this is the file as it is | the QA account reaches the Kubernetes route, the other account never does |
| 2 One percent | add the `scheduledRollout` with `percentage: {enabled: 1, disabled: 99}` | of 1,000 keys about 10 get `true` (14 in the check above); the same key gets the same answer every time |
| 3 Five percent | `{enabled: 5, disabled: 95}` | everybody who had `true` at 1 % still has it |
| 4 Refusal | `{enabled: 25, disabled: 75}` without a record, **not merged** | `make flags-lint` fails and names the availability record |
| 5 Above five percent | complete and sign `availability-record.yaml` (S36.44) beside the flag files, then 25, 50 and 100 % in three pull requests | the lint passes; the error rate and the p95 of the dashboard stay within the budgets for 30 minutes at each step |
| 6 Back to zero | remove `scheduledRollout`, and let the rule `qa-cohort` serve `disabled` | within a minute every evaluation answers `false`, also for the QA account, and the request rate of the route falls to the probes. **The removal alone is not enough:** a targeting rule wins over the default rule, so the cohort `qa` would keep the route |

Ask the relay directly to check a step without a caller:

```sh
kubectl -n flags port-forward svc/flags 1031 &
curl -s http://127.0.0.1:1031/ofrep/v1/evaluate/flags/user-service.k8s-exposure \
  -H 'Content-Type: application/json' -d '{"context":{"targetingKey":"rehearsal-1","cohort":"qa"}}'
```

## When something is wrong

Go to step 6 at once: it is the fastest way back and needs no deploy of the service. Roll the service back only when the fault is in the release ([operations.md](operations.md#canary-release-and-post-deploy-gate)). When the relay itself is down, a caller must take `false`; check this once by scaling the relay to zero in test.

## Record

Write into the issue: the date, the commit of the flag file at each step, the sample of step 2, the output of the lint in step 4, and the time that step 6 needed until the last request.
