{{- /*
The routes of the service in the API gateway, as the content of the route file that `service route-register` of
api-gateway-service reads (its docs/operations.md, "Register the routes of a service"). files/routes.json is the copy of
deploy/routes/user-service.json that `make check-gate-lanes` compares. This adds what depends on the environment: the public
host, the upstream, the origins of the browsers, and GET /version.json, which is no operation of the API.
The gateway refuses with 403 what its own reviewed list does not name (serviceAccounts in the values of its chart), and a set
that takes off a rate policy which an administrator attached there. This file can name no rate policy yet.
*/ -}}
{{- define "user-service.gatewayRoutes" -}}
{{- $host := trimPrefix "https://" (required "apiBaseUrl is required" .Values.apiBaseUrl) -}}
{{- $routes := list -}}
{{- range $route := (.Files.Get "files/routes.json" | fromJson).routes -}}
{{- $_ := unset $route "upstreamId" -}}
{{- $_ := set $route "upstream" $route.service -}}
{{- if hasKey $route "cors" -}}
{{- $_ := set $route.cors "origins" (list $.Values.frontendBaseUrl) -}}
{{- if eq $route.pathPattern "/api/graphql" -}}
{{- /* The CRM and the website send no cookie to GraphQL, so a page of the website cannot use the session of the CRM. */ -}}
{{- $_ := set $route.cors "origins" (concat $route.cors.origins $.Values.gatewayRoutes.graphqlOrigins) -}}
{{- $_ := set $route.cors "allowCredentials" false -}}
{{- end -}}
{{- end -}}
{{- $routes = append $routes $route -}}
{{- end -}}
{{- $version := dict "methods" (list "GET") "pathPattern" "/version.json" "service" "user-service" "upstream" "user-service" "anonymous" true "enforcement" "enforce" "bodyLimitBytes" 1024 "requestTimeoutMs" 30000 "idleTimeoutMs" 60000 "retryPolicy" "none" -}}
{{- dict "host" $host "routes" (append $routes $version) | toJson -}}
{{- end -}}

{{- /*
The context of the library templates of the route registration. The gateway and the policy vilna-tenancy-route-jobs know the
service by the name of its ServiceAccount, while the library knows the web workload.
*/ -}}
{{- define "user-service.routeContext" -}}
{{- $v := deepCopy (index .Values "vilna-service") -}}
{{- $_ := set $v "name" (include "user-service.serviceAccountName" .) -}}
{{- $_ := set $v "priorityClassName" .Values.priorityClassName -}}
{{- $_ := set $v.routeRegister "routes" (include "user-service.gatewayRoutes" . | fromJson) -}}
{{- toYaml $v -}}
{{- end -}}
