{{/*
Name of the chart, and the full name of the release objects (at most 63 characters, a DNS label).
*/}}
{{- define "user-service.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "user-service.fullname" -}}
{{- if .Values.fullnameOverride -}}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- $name := default .Chart.Name .Values.nameOverride -}}
{{- if contains $name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}
{{- end -}}

{{- define "user-service.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Labels: the selector labels never change after the first install (a Deployment selector is immutable). The web
workload has its own component label, so that the workers of the next stories never share its selector.
*/}}
{{- define "user-service.selectorLabels" -}}
app.kubernetes.io/name: {{ include "user-service.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/component: web
{{- end -}}

{{- define "user-service.labels" -}}
helm.sh/chart: {{ include "user-service.chart" . }}
{{ include "user-service.selectorLabels" . }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{- define "user-service.webName" -}}
{{- printf "%s-web" (include "user-service.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "user-service.serviceAccountName" -}}
{{- if .Values.serviceAccount.create -}}
{{- default (include "user-service.fullname" .) .Values.serviceAccount.name -}}
{{- else -}}
{{- default "default" .Values.serviceAccount.name -}}
{{- end -}}
{{- end -}}

{{/*
The image reference of every pod of the release: `vilna-service.image`, the key the Argo CD ApplicationSet of the platform
sets from the release record, pinned by digest. Only a local or throw-away cluster runs a tag (image.allowUnpinned).
*/}}
{{- define "user-service.image" -}}
{{- $image := .Values.image -}}
{{- $release := (index .Values "vilna-service").image -}}
{{- if and $image.allowUnpinned $image.tag -}}
{{- printf "%s:%s" (default $release.repository $image.repository) $image.tag -}}
{{- else if $release.digest -}}
{{- printf "%s@%s" $release.repository $release.digest -}}
{{- else -}}
{{- fail "vilna-service.image.digest is required: pin the image by its digest (sha256:...); image.allowUnpinned with image.tag is for a local or throw-away cluster only" -}}
{{- end -}}
{{- end -}}

{{/*
The egress classes of a role, as the labels that the network policies of the platform select (docs/platform-tenancy.md of
bootstrap-infrastructure). A role without a class reaches DNS and its own namespace only. Call with (dict "root" . "role" "web").
*/}}
{{- define "user-service.egressLabels" -}}
{{- $egress := index .root.Values.egress .role -}}
{{- range $class := $egress.classes }}
vilna.io/egress-{{ $class }}: "true"
{{- end }}
{{- if $egress.external }}
vilna.io/egress: external
{{- end }}
{{- end -}}

{{/*
The shutdown budget in seconds: the preStop sleep (the gateway drops the pod from its endpoints), then SHUTDOWN_GRACE_PERIOD
for the drain of in-flight requests, then a margin so that SIGKILL never arrives first. An explicit value must exceed
the first two.
*/}}
{{- define "user-service.terminationGracePeriodSeconds" -}}
{{- $l := .Values.lifecycle -}}
{{- $needed := add (int $l.preStopSleepSeconds) (int $l.shutdownGracePeriodSeconds) -}}
{{- if $l.terminationGracePeriodSeconds -}}
{{- if le (int $l.terminationGracePeriodSeconds) (int $needed) -}}
{{- fail (printf "lifecycle.terminationGracePeriodSeconds (%d) must exceed preStopSleepSeconds + shutdownGracePeriodSeconds (%d)" (int $l.terminationGracePeriodSeconds) (int $needed)) -}}
{{- end -}}
{{- int $l.terminationGracePeriodSeconds -}}
{{- else -}}
{{- add $needed (int $l.terminationMarginSeconds) -}}
{{- end -}}
{{- end -}}

{{/*
Variables that the chart sets itself from typed values: a config entry of the same name would be a second, conflicting source.
*/}}
{{- define "user-service.reservedEnv" -}}
APP_ENV APP_PORT APP_MANAGEMENT_PORT FRONTEND_BASE_URL API_BASE_URL SHUTDOWN_GRACE_PERIOD DATABASE_MAX_CONNECTIONS DATABASE_POOLED KAFKA_SSL_CA_FILE VALKEY_SSL_CA_FILE
{{- end -}}

{{/*
Settings that hold a credential or may carry one in a URL. They come from the Secret named by secret.existingSecret
(a sealed secret, story 15.4) and never from the ConfigMap: a config entry of the same name is refused.
*/}}
{{- define "user-service.secretEnv" -}}
DATABASE_URL DATABASE_MIGRATION_URL APP_SECRET VALKEY_URL VALKEY_LOCKOUT_URL OAUTH_PASSPHRASE OAUTH_ENCRYPTION_KEY TWO_FACTOR_ENCRYPTION_KEY MAIL_PAYLOAD_ENCRYPTION_KEY SMTP_PASSWORD KAFKA_SASL_PASSWORD OAUTH_GITHUB_CLIENT_SECRET OAUTH_GOOGLE_CLIENT_SECRET OAUTH_FACEBOOK_CLIENT_SECRET OAUTH_TWITTER_CLIENT_SECRET AVATAR_S3_ACCESS_KEY_ID AVATAR_S3_SECRET_ACCESS_KEY
{{- end -}}

{{/*
The credentials of each role (SEC-12). A pod receives exactly the names below, one secretKeyRef each, and never the whole
Secret: a worker holds no signing key and no token secret, and DATABASE_MIGRATION_URL is built by the migrate Job from the
Secret of the database cluster and never enters the Secret of the release. A name that the Secret lacks is skipped
(optional), so a credential that an integration does not use is simply not set; the service refuses the missing
credentials of an integration that is switched on.
*/}}
{{- define "user-service.webSecretEnv" -}}
DATABASE_URL APP_SECRET VALKEY_URL VALKEY_LOCKOUT_URL OAUTH_PASSPHRASE OAUTH_ENCRYPTION_KEY TWO_FACTOR_ENCRYPTION_KEY MAIL_PAYLOAD_ENCRYPTION_KEY SMTP_PASSWORD KAFKA_SASL_PASSWORD OAUTH_GITHUB_CLIENT_SECRET OAUTH_GOOGLE_CLIENT_SECRET OAUTH_FACEBOOK_CLIENT_SECRET OAUTH_TWITTER_CLIENT_SECRET AVATAR_S3_ACCESS_KEY_ID AVATAR_S3_SECRET_ACCESS_KEY
{{- end -}}

{{- define "user-service.outboxRelaySecretEnv" -}}
DATABASE_URL KAFKA_SASL_PASSWORD
{{- end -}}

{{- define "user-service.mailRelaySecretEnv" -}}
DATABASE_URL MAIL_PAYLOAD_ENCRYPTION_KEY SMTP_PASSWORD
{{- end -}}

{{- define "user-service.consumeSecretEnv" -}}
DATABASE_URL KAFKA_SASL_PASSWORD AVATAR_S3_ACCESS_KEY_ID AVATAR_S3_SECRET_ACCESS_KEY
{{- end -}}

{{- define "user-service.reapSecretEnv" -}}
DATABASE_URL KAFKA_SASL_PASSWORD
{{- end -}}

{{/*
The env entries of the credentials of one role. Call with (dict "root" . "names" (include "user-service.reapSecretEnv" .)).
*/}}
{{- define "user-service.secretEnvVars" -}}
{{- $secret := required "secret.existingSecret is required: the (sealed) Secret that holds DATABASE_URL, APP_SECRET and the other credentials" .root.Values.secret.existingSecret -}}
{{- range $name := splitList " " .names }}
- name: {{ $name }}
  valueFrom:
    secretKeyRef:
      name: {{ $secret }}
      key: {{ $name }}
      optional: true
{{- end }}
{{- end -}}

{{/*
Story 15.3: the background roles. Each role has its own component label, so that its selector never matches a pod of
another role (the web selector above carries component: web). Call with (dict "root" . "component" "worker-outbox").
*/}}
{{- define "user-service.roleSelectorLabels" -}}
app.kubernetes.io/name: {{ include "user-service.name" .root }}
app.kubernetes.io/instance: {{ .root.Release.Name }}
app.kubernetes.io/component: {{ .component }}
{{- end -}}

{{- define "user-service.roleLabels" -}}
helm.sh/chart: {{ include "user-service.chart" .root }}
{{ include "user-service.roleSelectorLabels" . }}
app.kubernetes.io/version: {{ .root.Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .root.Release.Service }}
{{- end -}}

{{- define "user-service.roleName" -}}
{{- printf "%s-%s" (include "user-service.fullname" .root) .component | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
The name of a hook Job: <release>-<component>-<10 hexadecimal digits>, other digits for every release. Argo CD finds the
result of a hook by its name and can read the Job of an earlier sync, so a fixed name can hide a failed migration
(VilnaCRM-Org/bootstrap-infrastructure#923; what this guarantees is in docs/operations.md, "Names of the hook Jobs").
The digits are a hash of the full name, the chart version, all values, the manifests of the calling template and `files`,
what the Job mounts from the chart. For the manifests the template renders itself once more, with `hookHash` set: the
names have no digits in that pass. Call with (dict "root" . "component" "migrate" "files" <text, optional>).
*/}}
{{- define "user-service.hookJobName" -}}
{{- $base := printf "%s-%s" (include "user-service.fullname" .root) .component -}}
{{- if .root.hookHash -}}
{{- $base -}}
{{- else -}}
{{- $manifests := include .root.Template.Name (merge (dict "hookHash" true) .root) -}}
{{- $hash := list $base .root.Chart.Version .root.Values $manifests .files | mustToJson | sha256sum | trunc 10 -}}
{{- printf "%s-%s" ($base | trunc 52 | trimSuffix "-") $hash -}}
{{- end -}}
{{- end -}}

{{/*
Kubernetes names are cut at 63 characters, so a long release name cuts two Deployments of the chart to one name and the
second replaces the first. Refused; a release whose names still differ keeps them. Call with the root context.
*/}}
{{- define "user-service.validateDeploymentNames" -}}
{{- $names := list (include "user-service.webName" .) -}}
{{- if .Values.workers.outbox.enabled -}}
{{- $names = append $names (include "user-service.roleName" (dict "root" . "component" "worker-outbox")) -}}
{{- end -}}
{{- if .Values.workers.events.enabled -}}
{{- $names = append $names (include "user-service.roleName" (dict "root" . "component" "worker-events")) -}}
{{- end -}}
{{- if ne (len $names) (len (uniq $names)) -}}
{{- fail (printf "the release name is too long: two Deployments would both be cut to one name (%s). Use a shorter release name or fullnameOverride" (join ", " $names)) -}}
{{- end -}}
{{- end -}}

{{/*
The grace period of a worker: it must exceed the drain (lifecycle.shutdownGracePeriodSeconds), because a worker ends its
loop at the next safe point after SIGTERM. Empty: the drain plus the margin.
*/}}
{{- define "user-service.workerTerminationGracePeriodSeconds" -}}
{{- $drain := int .Values.lifecycle.shutdownGracePeriodSeconds -}}
{{- if .Values.workers.terminationGracePeriodSeconds -}}
{{- if le (int .Values.workers.terminationGracePeriodSeconds) $drain -}}
{{- fail (printf "workers.terminationGracePeriodSeconds (%d) must exceed lifecycle.shutdownGracePeriodSeconds (%d)" (int .Values.workers.terminationGracePeriodSeconds) $drain) -}}
{{- end -}}
{{- int .Values.workers.terminationGracePeriodSeconds -}}
{{- else -}}
{{- add $drain (int .Values.lifecycle.terminationMarginSeconds) -}}
{{- end -}}
{{- end -}}

{{/*
One worker container. Call with (dict "root" . "name" "outbox-relay" "args" (list "outbox-relay") "secrets" (include
"user-service.outboxRelaySecretEnv" .) "resources" ... "maxConnections" ... "managementPort" ...). The
management listener (the Prometheus metrics) of each container takes its own port, because the containers of a pod share
one network namespace: APP_MANAGEMENT_PORT of the container env overrides the one of the configmap (envFrom), and the
container port is named after the container. The heartbeat file is private to the container (/tmp is shared by the containers of a pod) and `healthcheck --worker` reads
its age: the liveness probe fails when the loop has not beaten the file for workers.heartbeatMaxAgeSeconds.
*/}}
{{- define "user-service.workerContainer" -}}
{{- $root := .root -}}
{{- $file := printf "/tmp/%s.heartbeat" .name -}}
- name: {{ .name }}
  image: {{ include "user-service.image" $root | quote }}
  imagePullPolicy: {{ $root.Values.image.pullPolicy }}
  args:
    {{- range .args }}
    - {{ . }}
    {{- end }}
  securityContext:
    {{- toYaml $root.Values.containerSecurityContext | nindent 4 }}
  ports:
    - name: {{ .portName }}
      containerPort: {{ .managementPort }}
      protocol: TCP
  envFrom:
    - configMapRef:
        name: {{ include "user-service.fullname" $root }}
  env:
    - name: WORKER_HEARTBEAT_FILE
      value: {{ $file }}
    - name: WORKER_HEARTBEAT_MAX_AGE_SECONDS
      value: {{ $root.Values.workers.heartbeatMaxAgeSeconds | quote }}
    {{- include "user-service.secretEnvVars" (dict "root" $root "names" .secrets) | nindent 4 }}
    - name: DATABASE_MAX_CONNECTIONS
      value: {{ .maxConnections | quote }}
    - name: DATABASE_POOLED
      value: {{ $root.Values.database.pooled | quote }}
    # After the credentials: the port of this container wins over the APP_MANAGEMENT_PORT of the configmap.
    - name: APP_MANAGEMENT_PORT
      value: {{ .managementPort | quote }}
    {{- with $root.Values.extraEnv }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
  startupProbe:
    exec:
      command: ["/app/service", "healthcheck", "--worker"]
    {{- toYaml $root.Values.workers.probes.startup | nindent 4 }}
  livenessProbe:
    exec:
      command: ["/app/service", "healthcheck", "--worker"]
    {{- toYaml $root.Values.workers.probes.liveness | nindent 4 }}
  resources:
    {{- toYaml .resources | nindent 4 }}
  volumeMounts:
    - name: tmp
      mountPath: /tmp
    {{- if .kafka }}
    {{- include "user-service.kafkaCaMount" $root | nindent 4 }}
    {{- end }}
{{- end -}}

{{/*
The certificate authority of the Kafka brokers: a ConfigMap that the platform copies into the namespace of the service.
Mounted by the roles that talk to Kafka, which read it from KAFKA_SSL_CA_FILE.
*/}}
{{- define "user-service.kafkaCaMount" -}}
{{- if .Values.kafkaCa.configMap }}
- name: kafka-ca
  mountPath: {{ .Values.kafkaCa.mountPath }}
  readOnly: true
{{- end }}
{{- end -}}

{{- define "user-service.kafkaCaVolume" -}}
{{- if .Values.kafkaCa.configMap }}
- name: kafka-ca
  configMap:
    name: {{ .Values.kafkaCa.configMap }}
    items:
      - key: {{ .Values.kafkaCa.key }}
        path: ca.crt
{{- end }}
{{- end -}}

{{/*
The certificate authority of Valkey and its Sentinels, as the one of Kafka. Only the web role talks to Valkey.
*/}}
{{- define "user-service.valkeyCaMount" -}}
{{- if .Values.valkeyCa.configMap }}
- name: valkey-ca
  mountPath: {{ .Values.valkeyCa.mountPath }}
  readOnly: true
{{- end }}
{{- end -}}

{{- define "user-service.valkeyCaVolume" -}}
{{- if .Values.valkeyCa.configMap }}
- name: valkey-ca
  configMap:
    name: {{ .Values.valkeyCa.configMap }}
    items:
      - key: {{ .Values.valkeyCa.key }}
        path: ca.crt
{{- end }}
{{- end -}}

{{/*
The pod spec shared by the workers, the migrate Job and the reaper: no service account token, the pod security context,
an in-memory /tmp and the image pull secrets. Call with (dict "root" .), and with "job" true for
a Job, which takes jobPriorityClassName when it is set.
*/}}
{{- define "user-service.podCommon" -}}
automountServiceAccountToken: false
{{- with .root.Values.imagePullSecrets }}
imagePullSecrets:
  {{- toYaml . | nindent 2 }}
{{- end }}
{{- with (ternary (default .root.Values.priorityClassName .root.Values.jobPriorityClassName) .root.Values.priorityClassName (default false .job)) }}
priorityClassName: {{ . }}
{{- end }}
securityContext:
  {{- toYaml .root.Values.podSecurityContext | nindent 2 }}
{{- end -}}

{{- define "user-service.tmpVolume" -}}
- name: tmp
  emptyDir:
    medium: Memory
    sizeLimit: {{ .Values.tmpSizeLimit }}
{{- end -}}

{{/*
The key pairs are for the web pods only: no worker and no job mounts a signing key.
*/}}
{{- define "user-service.keyVolumes" -}}
{{- range $name, $key := .Values.keys }}
{{- if $key.existingSecret }}
- name: {{ $name }}-keys
  secret:
    secretName: {{ $key.existingSecret }}
    defaultMode: 288
{{- end }}
{{- end }}
{{- end -}}

{{/*
Story 15.5: the headless Service of the management port, which the ServiceMonitor selects.
*/}}
{{- define "user-service.metricsName" -}}
{{- printf "%s-metrics" (include "user-service.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- /*
Whether this release is the second installation of the chart, in the namespace of Kafka. The platform makes it to declare
the topics, users and rights (templates/kafka.yaml.txt); no other template may render anything there.
*/ -}}
{{- define "user-service.inKafka" -}}
{{- if has .Release.Namespace (list "kafka" "kafka-test") -}}true{{- end -}}
{{- end -}}
