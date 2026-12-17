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
The image reference. A release image is pinned by digest: repository@digest, or repository:tag@digest when a tag is
given for the reader. A tag without a digest is refused unless image.allowUnpinned is set (a local or throw-away cluster).
*/}}
{{- define "user-service.image" -}}
{{- $image := .Values.image -}}
{{- if $image.digest -}}
{{- if $image.tag -}}
{{- printf "%s:%s@%s" $image.repository $image.tag $image.digest -}}
{{- else -}}
{{- printf "%s@%s" $image.repository $image.digest -}}
{{- end -}}
{{- else if and $image.allowUnpinned $image.tag -}}
{{- printf "%s:%s" $image.repository $image.tag -}}
{{- else -}}
{{- fail "image.digest is required: pin the image by its digest (sha256:...); image.allowUnpinned with image.tag is for a local or throw-away cluster only" -}}
{{- end -}}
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
APP_ENV APP_PORT APP_MANAGEMENT_PORT FRONTEND_BASE_URL API_BASE_URL SHUTDOWN_GRACE_PERIOD
{{- end -}}

{{/*
Settings that hold a credential or may carry one in a URL. They come from the Secret named by secret.existingSecret
(a sealed secret, story 15.4) and never from the ConfigMap: a config entry of the same name is refused.
*/}}
{{- define "user-service.secretEnv" -}}
DATABASE_URL DATABASE_MIGRATION_URL APP_SECRET VALKEY_URL VALKEY_LOCKOUT_URL OAUTH_PASSPHRASE OAUTH_ENCRYPTION_KEY TWO_FACTOR_ENCRYPTION_KEY MAIL_PAYLOAD_ENCRYPTION_KEY SMTP_PASSWORD KAFKA_SASL_PASSWORD OAUTH_GITHUB_CLIENT_SECRET OAUTH_GOOGLE_CLIENT_SECRET OAUTH_FACEBOOK_CLIENT_SECRET OAUTH_TWITTER_CLIENT_SECRET AVATAR_S3_ACCESS_KEY_ID AVATAR_S3_SECRET_ACCESS_KEY
{{- end -}}
