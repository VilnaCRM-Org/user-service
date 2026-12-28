{{/* Name of the Secret that is created outside the chart. The chart never renders it. */}}
{{- define "service.secretName" -}}
{{- printf "%s-env" (index .Values "vilna-service").name -}}
{{- end -}}

{{/*
A Go duration of whole seconds, such as "10s", as a number. The chart refuses other forms so that the
shutdown budget below can be compared.
*/}}
{{- define "service.seconds" -}}
{{- if not (regexMatch "^[0-9]+s$" .) -}}
{{- fail (printf "service: SHUTDOWN_GRACE_PERIOD %q must be whole seconds, such as 10s" .) -}}
{{- end -}}
{{- trimSuffix "s" . | int -}}
{{- end -}}

{{/*
Whether this is the second release of the chart, in the namespace of Kafka. There the library
renders, from version 0.9.0, only the topics, users and rights (docs/deployment.md, "Kafka of the platform"), and this chart nothing.
*/}}
{{- define "service.inKafka" -}}
{{- if has .Release.Namespace (list "kafka" "kafka-test") -}}true{{- end -}}
{{- end -}}

{{/*
Every object of the library. The library only mounts its ConfigMap, so the Rollout gets the
reference to the Secret here; the render fails when the library no longer has the place for it.
*/}}
{{- define "service.objects" -}}
{{- $v := index .Values "vilna-service" -}}
{{- $grace := get ($v.config | default dict) "SHUTDOWN_GRACE_PERIOD" -}}
{{- if and $grace (gt (include "service.seconds" $grace | int) (int $v.drainSeconds)) -}}
{{- fail (printf "service: SHUTDOWN_GRACE_PERIOD %s is longer than drainSeconds %d" $grace (int $v.drainSeconds)) -}}
{{- end -}}
{{- $out := include "vilna-service.all" . -}}
{{- if and .Values.secretEnv.enabled (not (include "service.inKafka" .)) -}}
{{- $place := "\n( +)envFrom:\n" -}}
{{- if ne (len (regexFindAll $place $out -1)) 1 -}}
{{- fail "service: the library chart renders no single envFrom to add the Secret to; set config or adapt service.objects" -}}
{{- end -}}
{{- $secret := printf "\n${1}envFrom:\n${1}  - secretRef:\n${1}      name: %q\n" (include "service.secretName" .) -}}
{{- $out = regexReplaceAll $place $out $secret -}}
{{- end -}}
{{- $out -}}
{{- with include "service.gate" . }}
---
{{ . }}
{{- end -}}
{{- end -}}
