{{/* Namespaced helpers for the oghi chart. */}}
{{- define "oghi.name" -}}{{ .Chart.Name }}{{- end }}
{{- define "oghi.fullname" -}}{{ printf "%s-%s" .Release.Name .Chart.Name | trunc 63 | trimSuffix "-" }}{{- end }}
{{- define "oghi.labels" -}}
app.kubernetes.io/name: {{ include "oghi.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}
