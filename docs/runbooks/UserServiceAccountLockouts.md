# UserServiceAccountLockouts

Many accounts are being locked.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt` (group `user-service.authentication`).

## Meaning

`user_service_account_lockouts_total` grew by more than `observability.thresholds.accountLockouts` (10) within 15 minutes: that many accounts reached the limit of failed sign-ins (`SIGNIN_LOCKOUT_MAX_ATTEMPTS` from one network, `SIGNIN_LOCKOUT_ACCOUNT_MAX_ATTEMPTS` from all together).

## Impact

The owners of the locked accounts cannot sign in with a password for `SIGNIN_LOCKOUT_SECONDS` (15 minutes). The usual cause is an attack on passwords.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
```

```sh
kubectl -n $NS logs -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --since=30m --tail=-1 | grep -F '"auth.lockout"' > lockouts.log
grep -oE '"client_ip":"[^"]*"' lockouts.log | sort | uniq -c | sort -rn | head
grep -oE '"user_id":"[^"]*"' lockouts.log | sort -u | wc -l                         # how many accounts
```

## Mitigation

- Follow `UserServiceSigninFailures` to find the source and block it at the gateway.
- A lockout ends by itself. An owner who cannot wait resets the password, which clears the failed sign-ins of the account.
- After an attack, look for `auth.signin.success` lines from the same addresses: such an account is taken over. Its owner must reset the password, which ends every session.
- Do not delete the counters in Valkey: it would give the attacker a new set of attempts.
