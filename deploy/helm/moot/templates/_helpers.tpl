{{- define "moot.selector" -}}
app.kubernetes.io/name: moot
app.kubernetes.io/instance: {{ .Release.Name | quote }}
{{- end }}

{{- define "moot.metadata" -}}
name: {{ .Release.Name | quote }}
labels:
  {{- include "moot.selector" . | nindent 2 }}
  app.kubernetes.io/managed-by: {{ .Release.Service | quote }}
  app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
{{- end }}
