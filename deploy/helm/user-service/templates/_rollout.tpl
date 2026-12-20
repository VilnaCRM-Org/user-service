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
    {{- with .Values.podAnnotations }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
  labels:
    {{- include "user-service.labels" . | nindent 4 }}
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
          port: http
        {{- toYaml .Values.probes.startup | nindent 8 }}
      livenessProbe:
        httpGet:
          path: /healthz
          port: http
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
