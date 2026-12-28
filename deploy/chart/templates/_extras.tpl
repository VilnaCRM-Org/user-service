{{/*
Objects that the library does not have. They are off by default, because the AppProject that the
platform generates for a service behind the edge admits no Job and no Deployment (docs/deployment.md).
*/}}

{{/*
The context of the library helpers for one extra. Receives the root, the object name and the egress
of the pod, which replaces that of the app: an extra carries only the network classes it needs.
*/}}
{{- define "service.context" -}}
{{- $v := deepCopy (index .root.Values "vilna-service") -}}
{{- $_ := set $v "name" .name -}}
{{- with .egress -}}
{{- $_ := set $v "egress" . -}}
{{- end -}}
{{- toYaml (dict "v" $v) -}}
{{- end -}}

{{/*
The pod settings every extra shares. The name label differs from the Service name, so no extra
pod becomes a backend. No service account token is mounted.
*/}}
{{- define "service.podSpec" -}}
automountServiceAccountToken: false
enableServiceLinks: false
{{- with (index .Values "vilna-service").priorityClassName }}
priorityClassName: {{ . | quote }}
{{- end }}
securityContext:
  runAsNonRoot: true
  runAsUser: 65532
  seccompProfile:
    type: RuntimeDefault
volumes:
  - name: tmp
    emptyDir:
      sizeLimit: 64Mi
{{- end -}}

{{/* PreSync migration. Only DATABASE_URL comes from the Secret, never the whole Secret. */}}
{{- define "service.migrate" -}}
{{- if and .Values.migrate.enabled (not (include "service.inKafka" .)) -}}
{{- $v := index .Values "vilna-service" -}}
{{- $name := printf "%s-migrate" $v.name -}}
{{- $egress := dict "classes" (list "databases") "external" false -}}
{{- $ctx := merge (dict "root" .) (include "service.context" (dict "root" . "name" $name "egress" $egress) | fromYaml) -}}
apiVersion: batch/v1
kind: Job
metadata:
  name: {{ $name | quote }}
  namespace: {{ .Release.Namespace | quote }}
  labels:
    {{- include "vilna-service.labels" $ctx | nindent 4 }}
  annotations:
    argocd.argoproj.io/hook: PreSync
    argocd.argoproj.io/hook-delete-policy: BeforeHookCreation
spec:
  backoffLimit: 0
  activeDeadlineSeconds: {{ int .Values.migrate.activeDeadlineSeconds }}
  template:
    metadata:
      labels:
        {{- include "vilna-service.podLabels" $ctx | nindent 8 }}
    spec:
      restartPolicy: Never
      {{- include "service.podSpec" . | nindent 6 }}
      containers:
        - name: migrate
          image: {{ printf "%s@%s" $v.image.repository $v.image.digest | quote }}
          imagePullPolicy: IfNotPresent
          args: ["migrate"]
          env:
            - name: DATABASE_URL
              valueFrom:
                secretKeyRef:
                  name: {{ include "service.secretName" . | quote }}
                  key: DATABASE_URL
          resources:
            {{- toYaml .Values.migrate.resources | nindent 12 }}
          securityContext:
            {{- include "vilna-service.containerSecurityContext" . | nindent 12 }}
          volumeMounts:
            - name: tmp
              mountPath: /tmp
{{- end -}}
{{- end -}}

{{/* One Deployment per enabled worker: `service outbox-relay` and `service consume`. */}}
{{- define "service.workers" -}}
{{- $root := . -}}
{{- $v := index .Values "vilna-service" -}}
{{- $docs := list -}}
{{- range $key, $command := dict "consume" "consume" "outboxRelay" "outbox-relay" -}}
{{- $worker := get $root.Values.workers $key -}}
{{- if and $worker.enabled (not (include "service.inKafka" $root)) -}}
{{- $egress := $worker.egress | default (dict "classes" (list "databases" "kafka") "external" false) -}}
{{- $args := dict "root" $root "name" (printf "%s-%s" $v.name $command) "command" $command "worker" $worker "egress" $egress -}}
{{- $docs = append $docs (include "service.worker" $args) -}}
{{- end -}}
{{- end -}}
{{- join "\n---\n" $docs -}}
{{- end -}}

{{- define "service.worker" -}}
{{- $root := .root -}}
{{- $v := index $root.Values "vilna-service" -}}
{{- $ctx := merge (dict "root" $root) (include "service.context" . | fromYaml) -}}
apiVersion: apps/v1
kind: Deployment
metadata:
  name: {{ .name | quote }}
  namespace: {{ $root.Release.Namespace | quote }}
  labels:
    {{- include "vilna-service.labels" $ctx | nindent 4 }}
spec:
  replicas: {{ int .worker.replicas }}
  revisionHistoryLimit: 3
  selector:
    matchLabels:
      {{- include "vilna-service.selectorLabels" $ctx | nindent 6 }}
  template:
    metadata:
      labels:
        {{- include "vilna-service.podLabels" $ctx | nindent 8 }}
      annotations:
        checksum/config: {{ toJson $v.config | sha256sum | quote }}
    spec:
      terminationGracePeriodSeconds: {{ int $v.terminationGracePeriodSeconds }}
      {{- include "service.podSpec" $root | nindent 6 }}
        {{- /* The files the library mounts into the app, such as the Kafka CA. */}}
        {{- with $v.configFiles }}
        - name: config-files
          configMap:
            name: {{ $v.name | quote }}
            defaultMode: 292 # 0444
            items:
              {{- range . }}
              - key: {{ .key | quote }}
                path: {{ .key | quote }}
              {{- end }}
        {{- end }}
      containers:
        - name: {{ .command | quote }}
          image: {{ printf "%s@%s" $v.image.repository $v.image.digest | quote }}
          imagePullPolicy: IfNotPresent
          args: [{{ .command | quote }}]
          {{- if $v.metrics.enabled }}
          ports:
            - name: {{ $v.metrics.name | quote }}
              containerPort: {{ int $v.metrics.port }}
              protocol: TCP
          {{- end }}
          env:
            - name: WORKER_HEARTBEAT_FILE
              value: /tmp/worker-heartbeat
          envFrom:
            {{- if $root.Values.secretEnv.enabled }}
            - secretRef:
                name: {{ include "service.secretName" $root | quote }}
            {{- end }}
            - configMapRef:
                name: {{ $v.name | quote }}
          startupProbe:
            {{- include "service.heartbeat" (dict "period" 5 "failures" 30) | nindent 12 }}
          livenessProbe:
            {{- include "service.heartbeat" (dict "period" 10 "failures" 3) | nindent 12 }}
          resources:
            {{- toYaml .worker.resources | nindent 12 }}
          securityContext:
            {{- include "vilna-service.containerSecurityContext" $root | nindent 12 }}
          volumeMounts:
            - name: tmp
              mountPath: /tmp
            {{- range $v.configFiles }}
            - name: config-files
              mountPath: {{ .mountPath | quote }}
              subPath: {{ .key | quote }}
              readOnly: true
            {{- end }}
{{- if and $v.metrics.enabled $v.metrics.serviceMonitor.enabled }}
---
{{ include "service.workerMetrics" (dict "root" $root "ctx" $ctx "name" .name) }}
{{- end }}
{{- end -}}

{{/*
The ServiceMonitor of the library selects only the app. A worker gets the same one of its own, on a
headless Service that no route names.
*/}}
{{- define "service.workerMetrics" -}}
{{- $v := index .root.Values "vilna-service" -}}
apiVersion: v1
kind: Service
metadata:
  name: {{ .name | quote }}
  namespace: {{ .root.Release.Namespace | quote }}
  labels:
    {{- include "vilna-service.labels" .ctx | nindent 4 }}
spec:
  type: ClusterIP
  clusterIP: None
  selector:
    {{- include "vilna-service.selectorLabels" .ctx | nindent 4 }}
  ports:
    - name: {{ $v.metrics.name | quote }}
      port: {{ int $v.metrics.port }}
      targetPort: {{ $v.metrics.name | quote }}
      protocol: TCP
---
apiVersion: monitoring.coreos.com/v1
kind: ServiceMonitor
metadata:
  name: {{ .name | quote }}
  namespace: {{ .root.Release.Namespace | quote }}
  labels:
    {{- include "vilna-service.labels" .ctx | nindent 4 }}
spec:
  selector:
    matchLabels:
      {{- include "vilna-service.selectorLabels" .ctx | nindent 6 }}
  endpoints:
    - port: {{ $v.metrics.name | quote }}
      path: {{ $v.metrics.path | quote }}
{{- end -}}

{{/* A worker has no probe port, so the binary reads its own heartbeat file. */}}
{{- define "service.heartbeat" -}}
exec:
  command: ["/app/service", "healthcheck", "--worker"]
periodSeconds: {{ int .period }}
timeoutSeconds: 3
failureThreshold: {{ int .failures }}
{{- end -}}

{{/*
The gate after a sync: one k6 Job that runs files/gate.js against the Service, as a PostSync hook. A
failure fails the sync and rolls nothing back. Argo CD starts it after the Rollout is healthy, so the
canary analysis, not this Job, guards promotion (docs/operations.md, "Post-sync gate").
*/}}
{{- define "service.gate" -}}
{{- $g := .Values.gate | default dict -}}
{{- if and $g.enabled (not (include "service.inKafka" .)) -}}
{{- $v := index .Values "vilna-service" -}}
{{- if and $g.writes (eq $v.priorityClassName "vilna-prod") -}}
{{- fail "service: gate.writes must be false in prod: the gate reads only there" -}}
{{- end -}}
{{- $name := printf "%s-gate" $v.name -}}
{{- $script := required "service: gate.enabled needs files/gate.js in the chart" (.Files.Get "files/gate.js") -}}
{{- /* No network class: the gate calls only the Service of its own namespace. */}}
{{- $egress := dict "classes" (list) "external" false -}}
{{- $ctx := merge (dict "root" .) (include "service.context" (dict "root" . "name" $name "egress" $egress) | fromYaml) -}}
apiVersion: v1
kind: ConfigMap
metadata:
  name: {{ $name | quote }}
  namespace: {{ .Release.Namespace | quote }}
  labels:
    {{- include "vilna-service.labels" $ctx | nindent 4 }}
data:
  gate.js: |
    {{- $script | nindent 4 }}
---
apiVersion: batch/v1
kind: Job
metadata:
  name: {{ $name | quote }}
  namespace: {{ .Release.Namespace | quote }}
  labels:
    {{- include "vilna-service.labels" $ctx | nindent 4 }}
  annotations:
    argocd.argoproj.io/hook: PostSync
    argocd.argoproj.io/hook-delete-policy: BeforeHookCreation
spec:
  # One attempt: a gate that passes on the second try hides a flaky release.
  backoffLimit: 0
  activeDeadlineSeconds: {{ int $g.deadlineSeconds }}
  template:
    metadata:
      labels:
        {{- include "vilna-service.podLabels" $ctx | nindent 8 }}
    spec:
      restartPolicy: Never
      {{- include "service.podSpec" . | nindent 6 }}
        - name: scripts
          configMap:
            name: {{ $name | quote }}
      containers:
        - name: k6
          image: {{ $g.image | quote }}
          imagePullPolicy: IfNotPresent
          args: ["run", "--no-usage-report", "/scripts/gate.js"]
          workingDir: /tmp
          env:
            - name: HOME
              value: /tmp
            - name: BASE_URL
              value: {{ printf "http://%s:%d" $v.name (int (index $v.ports 0).port) | quote }}
            - name: WRITES
              value: {{ $g.writes | default false | toString | quote }}
            - name: MAX_P95_MS
              value: {{ int $g.maxP95Milliseconds | quote }}
          resources:
            {{- toYaml $g.resources | nindent 12 }}
          securityContext:
            {{- include "vilna-service.containerSecurityContext" . | nindent 12 }}
          volumeMounts:
            - name: tmp
              mountPath: /tmp
            - name: scripts
              mountPath: /scripts
              readOnly: true
{{- end -}}
{{- end -}}
