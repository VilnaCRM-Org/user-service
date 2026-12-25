{{/*
Helpers of the network policy and the sealed secrets (story 15.4).
*/}}

{{/*
The labels that select the pods of this release, whatever their role.
*/}}
{{- define "user-service.np.releaseLabels" -}}
app.kubernetes.io/name: {{ include "user-service.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{/*
One NetworkPolicy peer from a namespaceSelector and/or a podSelector. A peer with neither admits every pod, so it is an
error, never a rule. Call with (dict "name" "egress.pooler" "target" <values>).
*/}}
{{- define "user-service.np.peer" -}}
{{- $peer := dict -}}
{{- with .target.namespaceSelector }}{{ $_ := set $peer "namespaceSelector" . }}{{ end -}}
{{- with .target.podSelector }}{{ $_ := set $peer "podSelector" . }}{{ end -}}
{{- if not $peer -}}
{{- fail (printf "networkPolicy.%s needs a podSelector or a namespaceSelector: an empty peer would admit every pod" .name) -}}
{{- end -}}
{{- toYaml $peer -}}
{{- end -}}

{{/*
An egress rule to one in-cluster target on its ports (TCP). Call with (dict "name" "egress.pooler" "target" <values>).
*/}}
{{- define "user-service.np.egressRule" -}}
- to:
    - {{ include "user-service.np.peer" . | nindent 6 | trim }}
  ports:
    {{- range .target.ports }}
    - protocol: TCP
      port: {{ . }}
    {{- end }}
{{- end -}}

{{/*
The DNS rule. Call with (dict "dns" <list of one peer>).
*/}}
{{- define "user-service.np.dnsRule" -}}
- to:
    {{- toYaml .dns | nindent 4 }}
  ports:
    - protocol: UDP
      port: 53
    - protocol: TCP
      port: 53
{{- end -}}

{{/*
The public peers: any public address except the private ranges, or the explicit `to` list when it is set. Call with
(dict "target" <values of the rule> "ranges" <networkPolicy.egress.privateRanges>).
*/}}
{{- define "user-service.np.publicRule" -}}
- to:
    {{- if .target.to }}
    {{- toYaml .target.to | nindent 4 }}
    {{- else }}
    - ipBlock:
        cidr: 0.0.0.0/0
        except:
          {{- toYaml .ranges.ipv4 | nindent 10 }}
    - ipBlock:
        cidr: ::/0
        except:
          {{- toYaml .ranges.ipv6 | nindent 10 }}
    {{- end }}
  ports:
    {{- range .target.ports }}
    - protocol: TCP
      port: {{ . }}
    {{- end }}
{{- end -}}

{{/*
Credentials the service cannot start without in test and production (docs/environment.md): a SealedSecret that lacks
one is refused. The optional credentials (SMTP, Kafka, object store, social providers) may be left out.
*/}}
{{- define "user-service.requiredSecretEnv" -}}
DATABASE_URL APP_SECRET OAUTH_ENCRYPTION_KEY TWO_FACTOR_ENCRYPTION_KEY MAIL_PAYLOAD_ENCRYPTION_KEY VALKEY_URL
{{- end -}}

{{/*
One SealedSecret. Call with (dict "root" $ "name" <Secret name> "data" <encryptedData> "allowed" <list of names or nil>
"required" <list of names> "what" <path of the values for messages>). The value of every entry must have the shape of a
kubeseal blob (base64 that starts with "Ag"); a plaintext value fails the render.
*/}}
{{- define "user-service.sealedSecret" -}}
{{- $data := .data | default dict -}}
{{- if not $data -}}
{{- fail (printf "%s.encryptedData is empty: seal the credentials with kubeseal (docs/secrets.md)" .what) -}}
{{- end -}}
{{- range $key, $value := $data -}}
{{- if and $.allowed (not (has $key $.allowed)) -}}
{{- fail (printf "%s.encryptedData has %s, which is not a credential of the chart (%s)" $.what $key (join " " $.allowed)) -}}
{{- end -}}
{{- if not (regexMatch "^Ag[A-Za-z0-9+/]{16,}={0,2}$" (toString $value)) -}}
{{- fail (printf "%s.encryptedData.%s is not a kubeseal blob: never put a plaintext value in a values file (docs/secrets.md)" $.what $key) -}}
{{- end -}}
{{- end -}}
{{- range .required -}}
{{- if not (hasKey $data .) -}}
{{- fail (printf "%s.encryptedData lacks %s" $.what .) -}}
{{- end -}}
{{- end -}}
apiVersion: bitnami.com/v1alpha1
kind: SealedSecret
metadata:
  name: {{ .name }}
  labels:
    {{- include "user-service.labels" .root | nindent 4 }}
  annotations:
    # Applied before the pods that read it are replaced. The controller unseals on its own time, so a pod can still start
    # with the old value: docs/secrets.md says how to check.
    argocd.argoproj.io/sync-wave: "-1"
    {{- with .root.Values.sealedSecrets.annotations }}
    {{- toYaml . | nindent 4 }}
    {{- end }}
spec:
  encryptedData:
    {{- toYaml $data | nindent 4 }}
  template:
    metadata:
      name: {{ .name }}
      labels:
        {{- include "user-service.labels" .root | nindent 8 }}
    type: Opaque
{{- end -}}

{{- /*
The checksum of the sealed credentials, for the pod templates: the service reads its credentials and keys at start-up, so a
value that was sealed again must roll the pods. Otherwise a changed key would show only when a stable pod restarts, long
after the change and without a canary. Call with the root context.
*/ -}}
{{- define "user-service.sealedChecksum" -}}
{{- if .Values.sealedSecrets.enabled -}}
checksum/sealed-secrets: {{ dict "secret" .Values.sealedSecrets.secret "keys" .Values.sealedSecrets.keys | toJson | sha256sum }}
{{- end -}}
{{- end -}}
