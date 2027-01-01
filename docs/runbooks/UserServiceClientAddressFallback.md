# UserServiceClientAddressFallback

Requests fall back to the peer address as the client address.

Severity: warning. Alert defined in `deploy/chart/templates/prometheusrule.yaml.txt`; dashboard `deploy/observability/dashboards/user-service-overview.json`.

## Meaning

`user_service_client_address_fallbacks_total` grows: the service could not read the client address from the gateway headers (the peer is not in `GATEWAY_TRUSTED_CIDRS`, or an entry of the header is not an address) and used the peer address (FR-35). Two cases are not counted, although `client_ip` of the audit lines may then not be the client:

- a request without the header: `client_ip` is the address of the peer, whoever that is. Behind the gateway it is a gateway pod, which is outside `GATEWAY_TRUSTED_CIDRS` when the list does not cover the gateway;
- a header that names only trusted addresses, which the gateway sends when it does not know the client itself: `client_ip` is the leftmost address of the header, which is inside `GATEWAY_TRUSTED_CIDRS`.

So look for both: the real addresses of the gateway and edge pods, and any other address inside the configured range.

## Impact

Every client looks like the gateway: per-address rate limits, the cap on concurrent password checks and the sign-in lockout by address act on all users at once, so one noisy client can lock out the rest, and the audit log records the wrong address.

## Diagnosis

```sh
NS=users                # the namespace of the release
REL=user-service        # the release name
case $REL in *user-service*) FULL=$REL ;; *) FULL=$REL-user-service ;; esac   # the chart does not repeat its name; with fullnameOverride, set FULL to it
kubectl -n $NS get configmap "$FULL" >/dev/null || { echo "no ConfigMap $FULL: correct NS, REL or FULL" >&2; unset FULL; }
WEB_POD=$(kubectl -n $NS get pods -l app.kubernetes.io/instance=$REL,app.kubernetes.io/component=web --field-selector=status.phase=Running -o name | head -n 1)   # the web workload of prod is an Argo Rollout: name a pod
```

```sh
kubectl -n $NS get cm ${FULL:?} -o yaml | grep -E 'GATEWAY_TRUSTED_CIDRS'
kubectl -n $NS port-forward "${WEB_POD:?}" 9090:9090 &
curl -sS --retry 10 --retry-delay 1 --retry-connrefused --max-time 5 localhost:9090/metrics | grep client_address_fallbacks   # the fallbacks of this pod; no log line names them
kubectl -n <gateway-namespace> get pods -o wide     # the source addresses of the gateway pods
kubectl -n $NS exec "${WEB_POD:?}" -- /app/service healthcheck
```

## Mitigation

- Compare the gateway pod CIDR with `config.GATEWAY_TRUSTED_CIDRS` in the values of the environment and fix the list (a change needs a rollout: the ConfigMap checksum restarts the pods).
- If the gateway moved nodes or its network changed, add the new range, never `0.0.0.0/0`.
- Check that the gateway still sets the header named by `GATEWAY_CLIENT_IP_HEADER` (`x-forwarded-for` by default), and that it reads the client itself from the header of the edge (`clientAddress` in the values of the gateway).
