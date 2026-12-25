{{- /*
Helpers of the post-deploy gate and of the canary analysis (story 15.7).
*/ -}}

{{- /*
The name of the ConfigMap that holds the deployed smoke scripts and the OpenAPI snapshot.
*/ -}}
{{- define "user-service.gateScripts" -}}
{{- printf "%s-deployed-smoke" (include "user-service.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- /*
The pod of a gate or analysis Job. Call with (dict "root" . "component" "gate" "name" "smoke" "image" <image> "args" <list>
"env" <dict> "secretEnv" <dict name -> (name, key)> "resources" <resources>). The pod meets the restricted Pod Security profile like every pod of the release:
the root file system is read-only, /tmp is an in-memory volume, and the scripts are mounted read-only. No service account
token is mounted. The pods carry the name, instance and component labels that the network policies select.
*/ -}}
{{- define "user-service.gatePod" -}}
{{- $root := .root -}}
metadata:
  labels:
    {{- include "user-service.roleLabels" (dict "root" $root "component" .component) | nindent 4 }}
    {{- include "user-service.egressLabels" (dict "root" $root "role" "gate") | nindent 4 }}
    {{- with $root.Values.podLabels }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
spec:
  restartPolicy: Never
  {{- include "user-service.podCommon" (dict "root" $root "job" true) | nindent 2 }}
  containers:
    - name: {{ .name }}
      image: {{ .image | quote }}
      imagePullPolicy: IfNotPresent
      args:
        {{- toYaml .args | nindent 8 }}
      workingDir: /tmp
      env:
        - name: HOME
          value: /tmp
        {{- range $key, $value := .env }}
        - name: {{ $key }}
          value: {{ $value | quote }}
        {{- end }}
        {{- range $key, $ref := .secretEnv }}
        - name: {{ $key }}
          valueFrom:
            secretKeyRef:
              name: {{ $ref.name | quote }}
              key: {{ $ref.key | quote }}
        {{- end }}
      securityContext:
        {{- toYaml $root.Values.containerSecurityContext | nindent 8 }}
      resources:
        {{- toYaml .resources | nindent 8 }}
      volumeMounts:
        - name: tmp
          mountPath: /tmp
        - name: scripts
          mountPath: /scripts
          readOnly: true
  volumes:
    {{- include "user-service.tmpVolume" $root | nindent 4 }}
    - name: scripts
      configMap:
        name: {{ include "user-service.gateScripts" $root }}
{{- end -}}
