# UserServiceSigninFailures

Most sign-ins fail.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt` (group `user-service.authentication`).

## Meaning

More than `observability.thresholds.signinFailures` (100) requests to `/api/signin` were answered with a 4xx within 15 minutes, and they are more than half of all sign-ins. A 4xx is a wrong password, a locked account or a rate limit.

## Impact

Either somebody tries passwords, which the limits and the lockout slow down but do not hide, or a client sends sign-ins that cannot succeed and its users are shut out.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
```

```sh
kubectl -n $NS logs -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --since=30m --tail=-1 | grep -F '"auth.signin.failure"' > failures.log
grep -oE '"client_ip":"[^"]*"' failures.log | sort | uniq -c | sort -rn | head      # one address or many
grep -oE '"reason":"[^"]*"' failures.log | sort | uniq -c | sort -rn                # why they were refused
grep -cE '"account_ref":"' failures.log                                            # mostly addresses without an account; also an unknown passkey for an existing one
```

## Mitigation

- One or a few client addresses: block them at the gateway. The limits of the service act for each address, so an attack from many addresses needs the gateway.
- Many addresses against accounts that do not exist: a list of leaked passwords is being tried. Keep the lockout and the limits as they are, and watch `UserServiceAccountLockouts`.
- One client version or one origin after a release: roll that client back.
- Every address of the audit lines is the address of the gateway: see `UserServiceClientAddressFallback`.
- Never raise `SIGNIN_LOCKOUT_MAX_ATTEMPTS` or a rate limit to silence the alert.
