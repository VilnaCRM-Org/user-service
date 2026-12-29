{{- /*
The pod template of the web workload (story 15.7): shared by the Argo Rollout and by the plain Deployment that
rollout.enabled: false renders. Call with the root context. Both kinds select the pods by the same labels, so the
Service, the HPA and the PDB work with either.
*/ -}}
{{- define "user-service.webPodTemplate" -}}
metadata:
  annotations:
    # The service reads its settings at start-up, so a change of the ConfigMap rolls the pods.
    checksum/config: {{ include (print $.Template.BasePath "/configmap.yaml.txt") . | sha256sum }}
    {{- with include "user-service.sealedChecksum" . }}
    {{- . | nindent 4 }}
    {{- end }}
    {{- if (index .Values "vilna-service").routeRegister.enabled }}
    # A release that changes only the routes must also run the canary, whose last step registers them.
    checksum/routes: {{ include "user-service.gatewayRoutes" . | sha256sum }}
    {{- end }}
    {{- with .Values.podAnnotations }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
  labels:
    {{- include "user-service.labels" . | nindent 4 }}
    {{- include "user-service.egressLabels" (dict "root" . "role" "web") | nindent 4 }}
    {{- with .Values.podLabels }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
spec:
  serviceAccountName: {{ include "user-service.serviceAccountName" . }}
  automountServiceAccountToken: false
  {{- with .Values.imagePullSecrets }}
  imagePullSecrets:
    {{- toYaml . | nindent 4 }}
  {{- end }}
  {{- with .Values.priorityClassName }}
  priorityClassName: {{ . }}
  {{- end }}
  securityContext:
    {{- toYaml .Values.podSecurityContext | nindent 4 }}
  terminationGracePeriodSeconds: {{ include "user-service.terminationGracePeriodSeconds" . }}
  containers:
    - name: user-service
      image: {{ include "user-service.image" . | quote }}
      imagePullPolicy: {{ .Values.image.pullPolicy }}
      # The image entrypoint is the service binary; the role is its subcommand.
      args:
        - serve
      securityContext:
        {{- toYaml .Values.containerSecurityContext | nindent 8 }}
      ports:
        - name: http
          containerPort: {{ .Values.containerPort }}
          protocol: TCP
        - name: management
          containerPort: {{ .Values.managementPort }}
          protocol: TCP
      envFrom:
        - configMapRef:
            name: {{ include "user-service.fullname" . }}
      # Credentials, one secretKeyRef each (never the whole Secret): DATABASE_URL (the PgBouncer pooler of the
      # CloudNativePG cluster), APP_SECRET, the encryption keys, the SMTP and Kafka passwords, the OAuth client secrets
      # and the object-store keys. The web pod is the only role that mounts the signing keys below.
      env:
        {{- include "user-service.secretEnvVars" (dict "root" . "names" (include "user-service.webSecretEnv" .)) | nindent 8 }}
        - name: DATABASE_MAX_CONNECTIONS
          value: {{ .Values.database.maxConnections.web | quote }}
        - name: DATABASE_POOLED
          value: {{ .Values.database.pooled | quote }}
        # A new Valkey connection resolves the Sentinel and then the primary inside VALKEY_CONNECT_TIMEOUT: glibc sends a
        # lost DNS packet again after 1 s, not 5 s. ndots:3 asks for the full cluster names (4 dots) as they are; short
        # names such as pg-pooler.databases.svc still use the search domains first. The variable and not dnsConfig,
        # which the admission checker of the platform refuses (docs/operations.md, "Name lookups").
        - name: RES_OPTIONS
          value: "ndots:3 timeout:1 attempts:3"
        {{- with .Values.extraEnv }}
        {{- toYaml . | nindent 8 }}
        {{- end }}
      lifecycle:
        preStop:
          # The image has no shell, so the delay is the sleep action of the kubelet.
          sleep:
            seconds: {{ .Values.lifecycle.preStopSleepSeconds }}
      startupProbe:
        httpGet:
          path: /healthz
          port: management
        {{- toYaml .Values.probes.startup | nindent 8 }}
      livenessProbe:
        httpGet:
          path: /healthz
          port: management
        {{- toYaml .Values.probes.liveness | nindent 8 }}
      readinessProbe:
        httpGet:
          path: /api/health
          port: http
        {{- toYaml .Values.probes.readiness | nindent 8 }}
      resources:
        {{- toYaml .Values.resources | nindent 8 }}
      volumeMounts:
        - name: tmp
          mountPath: /tmp
        {{- range $name, $key := .Values.keys }}
        {{- if $key.existingSecret }}
        - name: {{ $name }}-keys
          mountPath: {{ $key.mountPath }}
          readOnly: true
        {{- end }}
        {{- end }}
        {{- include "user-service.kafkaCaMount" . | nindent 8 }}
        {{- include "user-service.valkeyCaMount" . | nindent 8 }}
        {{- with .Values.extraVolumeMounts }}
        {{- toYaml . | nindent 8 }}
        {{- end }}
  volumes:
    # The root file system is read-only, so /tmp is a small in-memory volume.
    - name: tmp
      emptyDir:
        medium: Memory
        sizeLimit: {{ .Values.tmpSizeLimit }}
    {{- range $name, $key := .Values.keys }}
    {{- if $key.existingSecret }}
    - name: {{ $name }}-keys
      secret:
        secretName: {{ $key.existingSecret }}
        # 0440 in octal: readable by the group of the pod (podSecurityContext.fsGroup), never by others.
        defaultMode: 288
    {{- end }}
    {{- end }}
    {{- include "user-service.kafkaCaVolume" . | nindent 4 }}
    {{- include "user-service.valkeyCaVolume" . | nindent 4 }}
    {{- with .Values.extraVolumes }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
  {{- with .Values.nodeSelector }}
  nodeSelector:
    {{- toYaml . | nindent 4 }}
  {{- end }}
  {{- with .Values.affinity }}
  affinity:
    {{- toYaml . | nindent 4 }}
  {{- end }}
  {{- with .Values.tolerations }}
  tolerations:
    {{- toYaml . | nindent 4 }}
  {{- end }}
  {{- if .Values.topologySpread.enabled }}
  topologySpreadConstraints:
    {{- range .Values.topologySpread.topologyKeys }}
    - maxSkew: {{ $.Values.topologySpread.maxSkew }}
      topologyKey: {{ . }}
      whenUnsatisfiable: {{ $.Values.topologySpread.whenUnsatisfiable }}
      labelSelector:
        matchLabels:
          {{- include "user-service.selectorLabels" $ | nindent 10 }}
    {{- end }}
  {{- end }}
{{- end -}}

{{- /*
The values of the library chart for the web workload, computed from the values of this chart, so that each setting has one
source. The schema of the library checks the static keys under `vilna-service`; vilna-service.validate checks the rest.
*/ -}}
{{- define "user-service.libraryValues" -}}
{{- $v := deepCopy (index .Values "vilna-service") -}}
{{- $l := .Values.lifecycle -}}
{{- /* The library only knows the API port; the probes of user-service.webPodTemplate replace these in the Rollout. */ -}}
{{- $probes := dict -}}
{{- range $kind, $path := dict "startup" "/healthz" "liveness" "/healthz" "readiness" "/api/health" -}}
{{- $_ := set $probes $kind (merge (dict "path" $path "port" "http") (deepCopy (index $.Values.probes $kind))) -}}
{{- end -}}
{{- /* route-register.yaml.txt and user-service.canaryStrategy register the routes, under the name of the service and not of this workload. */ -}}
{{- $own := dict
  "name" (include "user-service.webName" .)
  "replicas" (int .Values.replicaCount)
  "revisionHistoryLimit" (int .Values.rollout.revisionHistoryLimit)
  "ports" (list (dict "name" "http" "port" (int .Values.service.port) "containerPort" (int .Values.containerPort) "protocol" "TCP"))
  "metrics" (dict "enabled" false "serviceMonitor" (dict "enabled" false))
  "probes" $probes
  "lifecycle" (dict "preStop" (dict "seconds" (int $l.preStopSleepSeconds)))
  "drainSeconds" (int $l.shutdownGracePeriodSeconds)
  "terminationGracePeriodSeconds" (int (include "user-service.terminationGracePeriodSeconds" .))
  "autoscaling" (dict "enabled" .Values.autoscaling.enabled "maxReplicas" (int .Values.autoscaling.maxReplicas))
  "topologySpread" (dict "whenUnsatisfiable" .Values.topologySpread.whenUnsatisfiable)
  "resources" .Values.resources
  "egress" .Values.egress.web
  "priorityClassName" .Values.priorityClassName
  "routeRegister" (dict "enabled" false)
-}}
{{- toYaml (mergeOverwrite $v $own) -}}
{{- end -}}

{{- /*
The Rollout of the web workload: the Rollout of the library chart with what the library has no value for laid over it (the
role argument, the credentials, the signing keys, the user of the image, the canary Service and the analysis steps). A
list of this chart replaces the one of the library, except the spread constraint, which the library ties to the
ReplicaSet of a revision. Call with (dict "root" . "strategy" <canary strategy>).
*/ -}}
{{- define "user-service.webRollout" -}}
{{- $root := .root -}}
{{- $t := $root.Values.topologySpread -}}
{{- if and $t.enabled (or (ne (int $t.maxSkew) 1) (ne (join "," $t.topologyKeys) "kubernetes.io/hostname")) -}}
{{- fail "topologySpread: the Rollout of the library chart spreads over kubernetes.io/hostname with maxSkew 1 only; other values need rollout.enabled: false" -}}
{{- end -}}
{{- $ctx := dict "root" $root "v" (include "user-service.libraryValues" $root | fromYaml) -}}
{{- include "vilna-service.validate" $ctx -}}
{{- $rollout := include "vilna-service.rollout" $ctx | fromYaml -}}
{{- $own := include "user-service.webPodTemplate" $root | fromYaml -}}
{{- $container := mergeOverwrite (first $rollout.spec.template.spec.containers) (first $own.spec.containers) -}}
{{- $_ := unset $own.spec "topologySpreadConstraints" -}}
{{- $_ := set $own.spec "containers" (list $container) -}}
{{- $_ := set $rollout.spec "template" (mergeOverwrite $rollout.spec.template $own) -}}
{{- if $root.Values.topologySpread.enabled -}}
{{- $spread := first $rollout.spec.template.spec.topologySpreadConstraints -}}
{{- $_ := set $spread "labelSelector" (dict "matchLabels" (include "user-service.selectorLabels" $root | fromYaml)) -}}
{{- else -}}
{{- $_ := unset $rollout.spec.template.spec "topologySpreadConstraints" -}}
{{- end -}}
{{- $_ := set $rollout.metadata "labels" (mergeOverwrite $rollout.metadata.labels (include "user-service.labels" $root | fromYaml)) -}}
{{- $_ := set $rollout.spec "selector" (dict "matchLabels" (include "user-service.selectorLabels" $root | fromYaml)) -}}
{{- $_ := set $rollout.spec "strategy" (dict "canary" .strategy) -}}
{{- toYaml $rollout -}}
{{- end -}}

{{- /*
The canary strategy of the Rollout, from rollout.canary. Call with the root context.
*/ -}}
{{- define "user-service.canaryStrategy" -}}
{{- $c := .Values.rollout.canary -}}
{{- $name := include "user-service.webName" . -}}
{{- $analysisOn := .Values.analysis.enabled -}}
stableService: {{ $name }}
canaryService: {{ $name }}-canary
maxSurge: {{ if kindIs "string" $c.maxSurge }}{{ $c.maxSurge | quote }}{{ else }}{{ int $c.maxSurge }}{{ end }}
maxUnavailable: {{ if kindIs "string" $c.maxUnavailable }}{{ $c.maxUnavailable | quote }}{{ else }}{{ int $c.maxUnavailable }}{{ end }}
{{- with $c.trafficRouting }}
trafficRouting:
  {{- toYaml . | nindent 2 }}
{{- end }}
{{- if and $c.trafficRouting (not (kindIs "invalid" $c.abortScaleDownDelaySeconds)) }}
abortScaleDownDelaySeconds: {{ int $c.abortScaleDownDelaySeconds }}
{{- end }}
steps:
  {{- range $c.steps }}
  {{- if hasKey . "analysis" }}
  {{- if not (has .analysis (list "canary-smoke" "canary-health")) }}
  {{- fail (printf "rollout.canary.steps: analysis %s is not a template of the chart (canary-smoke, canary-health)" .analysis) }}
  {{- end }}
  {{- if not $analysisOn }}
  {{- fail "rollout.canary.steps holds an analysis step while analysis.enabled is false" }}
  {{- end }}
  - analysis:
      templates:
        - templateName: {{ include "user-service.fullname" $ }}-{{ .analysis }}
      args:
        - name: canary-service
          value: {{ $name }}-canary
        - name: rollout
          value: {{ $name }}
        - name: namespace
          value: {{ $.Release.Namespace }}
        - name: canary-hash
          valueFrom:
            podTemplateHashValue: Latest
  {{- else }}
  - {{ toYaml . | nindent 4 | trim }}
  {{- end }}
  {{- end }}
  {{- if (index .Values "vilna-service").routeRegister.enabled }}
  - analysis:
      templates:
        - templateName: route-register
  {{- end }}
{{- end -}}
