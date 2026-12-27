# Secrets, network policy and pod security

How the credentials of the service reach the cluster, who owns each one, how often it is rotated, and what the pods may reach. The chart is `deploy/chart/` (stories 15.2 and 15.4). No plaintext value is ever committed: a credential is sealed with `kubeseal` for one cluster and one namespace, and only the sealed blob is stored in the values of its environment.

## Contents

- [How the secrets are delivered](#how-the-secrets-are-delivered)
- [Sealing a value](#sealing-a-value)
- [Secret register and rotation cadence](#secret-register-and-rotation-cadence)
- [Rotating a secret](#rotating-a-secret)
- [Key change detection](#key-change-detection)
- [Network policy](#network-policy)
- [Pod security](#pod-security)

## How the secrets are delivered

With `sealedSecrets.enabled` the chart renders one `SealedSecret` for each Secret that the pods read, and the Sealed Secrets controller of the cluster unseals it into a `Secret` of the same name:

| Secret (the value that names it) | Keys | Read by |
| --- | --- | --- |
| `secret.existingSecret` (`user-service`) | the credentials of the register below, one key for each environment variable | one `secretKeyRef` for each credential a role reads (the table below); never the whole Secret |
| `keys.jwt.existingSecret` (`user-service-jwt-keys`) | `private.pem`, `public.pem` | mounted read-only at `keys.jwt.mountPath` of the web pods only |
| `keys.oauth.existingSecret` (`user-service-oauth-keys`) | `private.pem`, `public.pem` | mounted read-only at `keys.oauth.mountPath` of the web pods only |
| `gate.lanes.k6-smoke.oauthClientSecret` (`user-service-smoke-oauth-client`, test only) | `client-id`, `client-secret` | the last gate Job; sealed under `sealedSecrets.smokeClient` |

Each role receives only the credentials its command reads (SEC-12). A name that the Secret lacks is skipped (`optional: true`), and the service refuses the missing credential of an integration that is switched on:

| Role | Credentials | Signing keys |
| --- | --- | --- |
| web (`serve`) | `DATABASE_URL`, `APP_SECRET`, `VALKEY_URL`, `VALKEY_LOCKOUT_URL`, `OAUTH_PASSPHRASE`, `OAUTH_ENCRYPTION_KEY`, `TWO_FACTOR_ENCRYPTION_KEY`, `MAIL_PAYLOAD_ENCRYPTION_KEY`, `SMTP_PASSWORD`, `KAFKA_SASL_PASSWORD`, the `OAUTH_*_CLIENT_SECRET` keys, `AVATAR_S3_ACCESS_KEY_ID`, `AVATAR_S3_SECRET_ACCESS_KEY` | the JWT and OAuth key pairs |
| `outbox-relay` | `DATABASE_URL`, `KAFKA_SASL_PASSWORD` | none |
| `mail-relay` | `DATABASE_URL`, `MAIL_PAYLOAD_ENCRYPTION_KEY`, `SMTP_PASSWORD` | none |
| `consume` | `DATABASE_URL`, `KAFKA_SASL_PASSWORD`, `AVATAR_S3_ACCESS_KEY_ID`, `AVATAR_S3_SECRET_ACCESS_KEY` | none |
| `reap` | `DATABASE_URL`, `KAFKA_SASL_PASSWORD` | none |
| `migrate` Job | `DATABASE_MIGRATION_URL`, built from the `<cluster>-app` Secret of the database cluster | none |

`DATABASE_MIGRATION_URL` is not a key of the Secret of the release: the chart refuses it in `sealedSecrets.secret.encryptedData` and in `config`.

The values files of the test and production environments carry the sealed blobs under `sealedSecrets.*.encryptedData`. The blobs in the repository are placeholders of the right shape (`AgPlaceholderReplaceWithKubesealOutput`): replace each one with the output of `kubeseal` before the first deployment. The render refuses a name that is not a credential of the chart, a missing required credential, a key pair without both halves and a value that is not a `kubeseal` blob (base64 that starts with `Ag`), so a plaintext value cannot be committed by mistake; `make secrets-scan` is the second line of defence. A local cluster sets `sealedSecrets.enabled: false` and creates the Secret named in `values-local.yaml` itself (development values only).

The default scope of `kubeseal` is `strict`: a blob unseals only under the name and the namespace it was sealed for. Seal for the Secret name and the release namespace of the environment (`user-service-test` or `user-service`), and keep a different blob for each environment.

## Sealing a value

Install `kubeseal` and get the public certificate of the target cluster. On the VilnaCRM platform nobody may call the controller, so `kubeseal --fetch-cert` does not work: take the certificate out of the escrow file of the cluster and compare its fingerprint, as the page "Platform tree" in the docs of bootstrap-infrastructure describes. Nothing below puts a value on the command line or in a file that outlives the command.

```sh
# Once for each cluster: the public certificate of the sealing key (it is not a secret).
openssl pkcs12 -in <escrow-file>.p12 -nokeys -clcerts -out sealed-secrets-<environment>.pem

# One credential: read the value from the terminal, seal it for the Secret and the namespace, print the blob.
read -rs value
printf '%s' "$value" | kubeseal --raw --cert sealed-secrets-<environment>.pem \
  --namespace <namespace> --name user-service --scope strict --from-file=/dev/stdin
unset value
```

Paste the printed blob under the name of the variable in `sealedSecrets.secret.encryptedData` (or `private.pem` and `public.pem` under `sealedSecrets.keys.<jwt|oauth>.encryptedData`) in `values-test.yaml` or `values-prod.yaml`. Generate a fresh random value (`openssl rand -base64 48`; at least 32 bytes is required in prod) for `APP_SECRET`, `OAUTH_ENCRYPTION_KEY` and `MAIL_PAYLOAD_ENCRYPTION_KEY`, a fresh key of exactly 32 bytes (`openssl rand -base64 32`) for `TWO_FACTOR_ENCRYPTION_KEY` and a fresh RSA pair (`openssl genrsa`) for each key pair; never reuse a value between environments, and never reuse a development value.

The test and production values files carry placeholder blobs for `AVATAR_S3_ACCESS_KEY_ID` and `AVATAR_S3_SECRET_ACCESS_KEY` next to the required credentials; the plain settings that go with them (`AVATAR_S3_ENDPOINT` as `https://<account>.r2.cloudflarestorage.com`, `AVATAR_S3_REGION=auto`, `AVATAR_S3_BUCKET`, `KAFKA_BOOTSTRAP_SERVERS`, `SMTP_HOST` and `FEATURE_FLAGS_OFREP_URL`) are in `config` of the same files. Replace `<account>` with the Cloudflare account id and `<avatar-host>` in `AVATAR_PUBLIC_BASE_URL` with the public host of the bucket before a release: the service refuses to start on a placeholder. `SMTP_HOST` is the mail catcher in test and `smtp-relay.brevo.com` in production; `SMTP_PASSWORD` is needed in production only, and `KAFKA_SASL_PASSWORD` in both. `scripts/service/platform-readiness.py --env test` names every placeholder that is left. A mail that a wrong host cannot take stays in `mail_deliveries` and is retried (see `docs/operations.md`).

### Seal all values of an environment

Run the blocks in one Bash session; another shell, such as the zsh of macOS, reads a prompt differently. The first block refuses any other shell. Its lines with `cert` and `cluster` are for test; production takes `ns=user-service`, `valkey=valkey`, `kafka=kafka`, `cluster=main` and its own certificate. The block also ends when the certificate is not the one of the cluster, because `kubeseal` accepts any certificate and the cluster could then open nothing. Each output line is the name of a value and its sealed blob, which is no secret; a line with `FAILED` means that this value must be made again. The last block also shows the identifier of the smoke client and the SHA-256 of its secret. No secret value is shown, stored in a file or put on a command line.

```bash
bash
```

```bash
[ -n "$BASH_VERSION" ] || exit 1
set -o pipefail
cert=sealed-secrets-test.pem ns=user-service-test valkey=valkey-test kafka=kafka-test
cluster=rehearsal
# The certificate must have the SHA-256 that bootstrap-infrastructure names for this cluster
settings=https://raw.githubusercontent.com/VilnaCRM-Org/bootstrap-infrastructure/main/pulumi/clusters/Pulumi.$cluster.yaml
want=$(curl -fsS "$settings" | sed -n 's/.*sealingCertSha256: *//p')
have=$(openssl x509 -in "$cert" -outform DER | openssl dgst -sha256 -r | cut -d ' ' -f 1)
if [ "${#want}" -ne 64 ] || [ "$want" != "$have" ]; then echo "$cert is not the certificate of the cluster" >&2; exit 1; fi
# seal <namespace> <name of the Secret> <name of the value>: reads the value from the standard input
seal() {
  local plain blob
  IFS= read -rd '' plain
  [ -n "$plain" ] || { echo "$3: FAILED, the value is empty" >&2; return 1; }
  blob=$(printf '%s' "$plain" | kubeseal --raw --scope strict --cert "$cert" --namespace "$1" --name "$2" --from-file=/dev/stdin) \
    || { echo "$3: FAILED" >&2; return 1; }
  printf '%s: %s\n' "$3" "$blob"
}
```

The values that nobody has to know:

```bash
for value in APP_SECRET OAUTH_ENCRYPTION_KEY MAIL_PAYLOAD_ENCRYPTION_KEY; do
  openssl rand -base64 48 | tr -d '\n' | seal "$ns" user-service "$value"
done
openssl rand -base64 32 | tr -d '\n' | seal "$ns" user-service TWO_FACTOR_ENCRYPTION_KEY
for pair in jwt oauth; do
  if key=$(openssl genrsa 2> /dev/null) && [ -n "$key" ]; then
    printf '%s\n' "$key" | seal "$ns" "user-service-$pair-keys" "$pair private.pem"
    printf '%s\n' "$key" | openssl rsa -pubout 2> /dev/null | seal "$ns" "user-service-$pair-keys" "$pair public.pem"
  else
    echo "$pair: FAILED, no key was made" >&2
  fi
  unset key
done
```

The passwords that the platform must know too. The two lines `add-on databases` go into the values of that add-on in bootstrap-infrastructure. The line `Secret valkey-acl` is the key `user-service` of the SealedSecret `valkey-acl`, which the person who switches Valkey on creates together with the other keys of it (`valkey.md` of bootstrap-infrastructure):

```bash
# fresh <name>: makes a password, and says so when that fails
fresh() { password=$(openssl rand -hex 32) && [ "${#password}" -eq 64 ] || { echo "$1: FAILED, no password was made" >&2; return 1; }; }
if fresh databases; then
  printf '%s' "$password" | seal databases users-login 'add-on databases, databases.users.encryptedPassword'
  printf '%s' "$password" | seal "$ns" pg-role-users 'add-on databases, databases.users.copy.encryptedPassword'
  printf 'postgres://users:%s@pg-pooler.databases.svc:5432/users?sslmode=require' "$password" | seal "$ns" user-service DATABASE_URL
fi
if fresh Kafka; then
  printf '%s' "$password" | seal "$kafka" kafka-user-user-service sealedUsers.platform.user-service
  printf '%s' "$password" | seal "$ns" user-service KAFKA_SASL_PASSWORD
fi
if fresh Valkey; then
  printf '%s' "$password" | sha256sum | cut -d ' ' -f 1 | tr -d '\n' | seal "$valkey" valkey-acl 'Secret valkey-acl, key user-service'
  scheme=rediss host=valkey-0.valkey-test.svc.cluster.local:6379 store=0
  [ "$valkey" = valkey-test ] || { scheme=rediss+sentinel store=valkey; host=valkey-sentinel.valkey.svc.cluster.local:26379; }
  printf '%s://user-service:%s@%s/%s' "$scheme" "$password" "$host" "$store" | seal "$ns" user-service VALKEY_URL
fi
unset password
```

The values that Cloudflare and Brevo show. Run the lines one at a time: each one asks for its value and does not show it. The last one is for production only.

```bash
ask() { read -rsp "$1: " value; echo; printf '%s' "$value" | seal "$ns" user-service "$1"; unset value; }
```

```bash
ask AVATAR_S3_ACCESS_KEY_ID
```

```bash
ask AVATAR_S3_SECRET_ACCESS_KEY
```

```bash
ask SMTP_PASSWORD
```

The OAuth client of the smoke test, for test only. Keep the identifier and the sum for the database ([Order of the first deploy](platform.md#order-of-the-first-deploy)):

```bash
if id=$(openssl rand -hex 8) && secret=$(openssl rand -hex 32) && [ "${#id}/${#secret}" = 16/64 ]; then
  printf 'smoke-%s' "$id" | seal "$ns" user-service-smoke-oauth-client client-id
  printf '%s' "$secret" | seal "$ns" user-service-smoke-oauth-client client-secret
  printf 'identifier: smoke-%s, SHA-256 of the secret: %s\n' "$id" "$(printf '%s' "$secret" | sha256sum | cut -d ' ' -f 1)"
else
  echo 'smoke client: FAILED, no value was made' >&2
fi
unset secret
```

`SMTP_USERNAME` in `values-prod.yaml` is the SMTP login that Brevo shows next to the key. It is no secret and is not sealed.

## Secret register and rotation cadence

Every variable of `docs/environment.md` that holds a credential, with the team that owns it and how often it is rotated. "On compromise" means that the value is rotated at once when it leaks or when a person with access leaves, besides the cadence. `make helm-test` fails when a variable of the chart's credential list is not documented in `docs/environment.md`.

| Variable | Purpose | Owner | Rotation | Notes |
| --- | --- | --- | --- | --- |
| `DATABASE_URL` | PostgreSQL through the PgBouncer pooler (application login) | Platform | 90 days | The password lives in the CloudNativePG role Secret; rotate there, then reseal the URL. In prod the URL must carry `sslmode=require` (or `verify-ca`, `verify-full`) |
| `DATABASE_MIGRATION_URL` | PostgreSQL through the `-rw` service (schema owner, migrate Job only) | Platform | 90 days | The chart builds it in the migrate Job from the `<cluster>-app` Secret of CloudNativePG (`sslmode` from `migrate.database.sslMode`, `require` by default); it is never in the Secret of the release and no other pod receives it. Rotate with the cluster credentials |
| `APP_SECRET` | Application secret (signing of non-token values) | Service team | 180 days | Rotation invalidates what it signed; do it in a quiet window |
| `OAUTH_ENCRYPTION_KEY` | Encrypts authorization codes and refresh tokens | Service team | 180 days | Rotation signs everyone out; announce it |
| `TWO_FACTOR_ENCRYPTION_KEY` | Encrypts the two-factor secrets | Service team | 365 days | Re-encrypt the stored secrets first (a data migration); never swap the key alone |
| `MAIL_PAYLOAD_ENCRYPTION_KEY` | Encrypts the payload of a pending mail | Service team | 180 days | Drain the mail backlog first, or pending mails become unreadable |
| `OAUTH_PASSPHRASE` | Passphrase of the OAuth private key | Service team | With the OAuth key pair | Empty when the key has none |
| `VALKEY_URL` | Valkey cache and rate-limit state | Platform | 90 days | The password is in the URL; in prod it must be `rediss://`, or `rediss+sentinel://` when it names the Sentinels, as on the platform |
| `VALKEY_LOCKOUT_URL` | Valkey of the sign-in lockout counters | Platform | 90 days | Omit when it equals `VALKEY_URL` |
| `SMTP_PASSWORD` | Login at the SMTP relay | Platform | 180 days | Rotate at the provider, then reseal |
| `KAFKA_SASL_PASSWORD` | SASL login to Kafka | Platform | 90 days | Sealed twice, also for the user at the brokers: that one first, then the rolling restart, in which the consumer groups reconnect |
| `OAUTH_GITHUB_CLIENT_SECRET` | Client secret of the GitHub sign-in application | Service team | 365 days | Rotate in the provider console; on compromise at once |
| `OAUTH_GOOGLE_CLIENT_SECRET` | Client secret of the Google sign-in application | Service team | 365 days | As above |
| `OAUTH_FACEBOOK_CLIENT_SECRET` | Client secret of the Facebook sign-in application | Service team | 365 days | As above |
| `OAUTH_TWITTER_CLIENT_SECRET` | Client secret of the Twitter sign-in application | Service team | 365 days | As above |
| `AVATAR_S3_ACCESS_KEY_ID` | Access key id of the object store (R2) | Platform | 90 days | Rotate with the secret access key; create the new token before deleting the old |
| `AVATAR_S3_SECRET_ACCESS_KEY` | Secret access key of the object store (R2) | Platform | 90 days | As above |
| `JWT_PRIVATE_KEY_FILE`, `JWT_PUBLIC_KEY_FILE` | Key pair that signs and verifies the access tokens (`user-service-jwt-keys`) | Service team | 365 days | Access tokens live 15 minutes and end with the old pair; both halves change together ("Key change detection") |
| `OAUTH_PRIVATE_KEY_FILE`, `OAUTH_PUBLIC_KEY_FILE` | Key pair of the OAuth authorization server (`user-service-oauth-keys`) | Service team | 365 days | Both halves change together; every OAuth access token ends with the old pair |

Not secrets of the service, and never sealed into it: `DB_PASSWORD`, `DB_TEST_PASSWORD`, `DB_ADMIN_PASSWORD`, `OBJECT_STORE_PASSWORD` (the compose stack, development values only) and `GITHUB_TOKEN` (a build secret of the development image, owned by the person who runs the build).

The sealing key is owned by Platform and kept in escrow outside the cluster. The platform does not renew it by itself; after it was rotated, every value is sealed again with the new certificate. Rotate the sealed values by the cadence above, not by the key.

## Rotating a secret

1. Create the new value at its source (database role, provider console, `openssl`).
2. Seal it for each environment as above and replace the blob in the values file of that environment.
3. Merge the change; Argo CD applies the `SealedSecret`, the controller updates the `Secret`. The pods read the environment at start, so the rolling update that the chart's checksum or a restart triggers picks the value up. A pod can start before the controller has updated the `Secret`: check that the `Secret` is newer than the merge and that the pods are newer than the `Secret`, and restart the Rollout and the workers if not. Valkey reads the hashes of its passwords only at its start: after a new password for `VALKEY_URL`, first restart Valkey as `valkey.md` of bootstrap-infrastructure describes, then the Rollout and the workers. In between, the service cannot use Valkey, so choose a quiet hour.
4. Only after that check: watch the sign-in and registration outcomes of the dashboard for one hour, then revoke the old value at its source.

## Key change detection

A key that is lost and generated again breaks what was made with the old one: the access tokens, the OAuth grants and the second factor of every account. Two checks stop the service before that happens.

- **At the start** the private and the public file of the JWT keys must be one pair. If they are not, the service exits with status 2 and names `JWT_PUBLIC_KEY_FILE`. So the two halves always change together: the service reads one public key only and cannot accept the tokens of two pairs.
- **After the start** `service serve` compares a fingerprint of each key with the one in the table `key_fingerprints`. The first process that uses a database records them. On another key it logs `a key changed, shutting down`, finishes the open requests and exits with status 1. A value that is sealed again rolls the pods (the pod template has a checksum of the sealed values), so the canary normally finds it (it can miss it when the controller unseals after the new pods have started): it restarts, never becomes ready for good, and the old version keeps serving until the Rollout gives up. A Secret that was changed in the cluster by hand has no such canary; the next pod that restarts stops. If the database cannot be reached, the check waits and tries again. When the database answers with an error, such as a missing table, it logs `the fingerprints of the keys could not be compared` once as a warning.

The names of the keys are `jwt`, `oauth`, `oauth-encryption` and `two-factor-encryption`. The table holds a SHA-256 of each key, never a key.

To rotate a key on purpose:

1. Seal the new value (both halves of a pair) and set `ACCEPTED_KEY_CHANGES` in `config` to the name of the key, in the same change. The sealed values are synced before the pods, but the controller unseals them on its own time.
2. Deploy. The new pods log `accepted the change of a key` and record the new fingerprint. If a new pod does not log it, it started with the old key: restart the Rollout. While the canary runs, an old pod that restarts takes the new key too, and the other old pods still use the old one; so do it in a quiet hour.
3. Remove `ACCEPTED_KEY_CHANGES` with the next change. While it is set, the key is not protected.

A rollback to the old key is a change too: keep or set the name in `ACCEPTED_KEY_CHANGES` for it. Never accept `two-factor-encryption` without a migration that encrypts the stored secrets again.

## Network policy

On the VilnaCRM platform the tenancy owns the network policies: `values-test.yaml` and `values-prod.yaml` switch those of the chart off, and each pod carries the labels `vilna.io/egress-<class>` of what it may reach ([platform.md](platform.md)). The rest of this section is about another cluster.

With `networkPolicy.enabled` (the default) the chart renders a default-deny policy for every pod of the release and one policy for each role. A pod reaches only what its role needs:

| Role (component label) | Ingress | Egress |
| --- | --- | --- |
| web (`web`) | the gateway to 8080; Prometheus to 9090 | the pooler, Valkey, Kafka, the GO Feature Flag relay, DNS, public HTTPS 443 (object store R2 and the social sign-in providers) |
| workers (`worker-outbox`, `worker-events`) | Prometheus to 9090 | the pooler, Kafka, SMTP 587, DNS |
| migrate Job (`migrate`) | none | the `-rw` service of the database (never the pooler), DNS |
| reaper CronJob (`reap`) | none | the pooler, DNS |

Public rules never reach RFC 1918 ranges, link-local (the cloud metadata address included), CGNAT, loopback or unique-local addresses (`networkPolicy.egress.privateRanges`); everything in the cluster is reached only through a named peer. `networkPolicy.egress.https.to` and `.smtp.to` narrow the public rules to an egress gateway or fixed addresses (NetworkPolicy cannot name a host, so allow-listing the provider hosts needs an egress gateway or a CNI that supports it). The namespaces and labels of the gateway, Prometheus, the pooler, Valkey, Kafka and the flag relay are values (`networkPolicy.ingress.*` and `networkPolicy.egress.*`); set them for the environment in its values file. A peer with neither a namespace nor a pod selector is refused, because an empty peer would admit every pod. The cluster CNI must enforce NetworkPolicy (k3s does, through its embedded controller, unless it is disabled).

## Pod security

Every pod of the chart meets the Pod Security Standard `restricted`: non-root (uid 10001), read-only root file system, `allowPrivilegeEscalation: false`, all capabilities dropped, `seccompProfile: RuntimeDefault`, no host namespaces, and no ServiceAccount token (`automountServiceAccountToken: false`; the service never calls the Kubernetes API). `values.schema.json` refuses a `podSecurityContext` or `containerSecurityContext` below that profile, and the unit tests check the rendered pods.

The chart does not own the namespace. Label the namespace of each environment so that the cluster enforces the profile too:

```yaml
apiVersion: v1
kind: Namespace
metadata:
  name: <namespace>
  labels:
    pod-security.kubernetes.io/enforce: restricted
    pod-security.kubernetes.io/enforce-version: latest
    pod-security.kubernetes.io/audit: restricted
    pod-security.kubernetes.io/warn: restricted
```
