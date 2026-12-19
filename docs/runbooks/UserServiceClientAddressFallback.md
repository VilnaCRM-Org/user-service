# UserServiceClientAddressFallback

Requests fall back to the peer address as the client address.

Severity: warning. Alert defined in `deploy/helm/user-service/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_client_address_fallbacks_total` grows: the service could not read the client address from the gateway headers (the peer is not in `GATEWAY_TRUSTED_CIDRS`, or the header is missing) and used the peer address (FR-35).

## Impact

Every client looks like the gateway: per-address rate limits and the sign-in lockout by address act on all users at once, so one noisy client can lock out the rest, and the audit log records the wrong address.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name; the objects are <REL>-user-service-web and so on
```

```sh
kubectl -n $NS get cm $REL-user-service -o yaml | grep -E 'GATEWAY_TRUSTED_CIDRS'
kubectl -n $NS logs -l app.kubernetes.io/component=web --since=15m | grep -i 'client address' | tail
kubectl -n $NS get pods -n <gateway-namespace> -o wide     # the source addresses of the gateway pods
kubectl -n $NS exec deploy/$REL-user-service-web -- /app/service healthcheck
```

## Mitigation

- Compare the gateway pod CIDR with `config.GATEWAY_TRUSTED_CIDRS` in the values of the environment and fix the list (a change needs a rollout: the ConfigMap checksum restarts the pods).
- If the gateway moved nodes or its network changed, add the new range, never `0.0.0.0/0`.
- Check that the gateway still sets the header named by `GATEWAY_CLIENT_IP_HEADER` (`x-forwarded-for` by default).
