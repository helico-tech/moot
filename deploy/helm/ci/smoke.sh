#!/usr/bin/env bash
# Only on a disposable Linux runner. K3s includes Traefik, local storage and a NetworkPolicy controller.
set -euo pipefail
fail() { echo "chart: $*" >&2; exit 1; }
[[ ${GITHUB_ACTIONS:-} = true && ${RUNNER_OS:-} = Linux ]] || fail 'needs a disposable Linux runner'
chart=deploy/helm/moot
host=chat.example.com
umask 077
work=$(mktemp -d)
export KUBECONFIG="$work/kubeconfig"
node=''
cleanup() {
  if [[ $? != 0 && -s $KUBECONFIG ]]; then
    kubectl --request-timeout=5s get pods -A || true
    kubectl --request-timeout=5s -n kube-system get deployments,daemonsets,services || true
    kubectl --request-timeout=5s -n kube-system get events --field-selector type=Warning || true
    kubectl --request-timeout=5s -n moot get ingress,services,endpointslices,pvc || true
    kubectl --request-timeout=5s -n moot get events || true
  fi
  if [[ -n $node ]]; then docker rm -fv "$node" >/dev/null || true; fi
  rm -rf "$work"
}
trap cleanup EXIT

helm lint --strict "$chart" --set host="$host"
if helm template moot "$chart" >"$work/error" 2>&1; then fail 'accepted a missing host'; fi
grep -q host "$work/error" || fail 'did not say to set host'
for wrong in replicas=2 config.url=x config.addr=x config.data=x config.metrics=x metrics.enabled=true \
  gateway.name=edge,ingress.className=traefik config.database=postgres config.postgres_url_file=/run/secrets/moot/db \
  config.uploads=s3 config.uploads=azure config.s3_web_identity_token_file=/run/token \
  config.azure_federated_token_file=/run/token config.oidc_client_secret=not-a-real-secret; do
  if helm template moot "$chart" --set host="$host" --set "$wrong" >/dev/null 2>&1; then fail "accepted $wrong"; fi
done

# The chart takes a path, not the login secret, and needs its mount.
login=(--set-string config.oidc_issuer=https://id.example.com,config.oidc_client_id=moot \
  --set-string 'config.oidc_name=Stroopwafel ID,config.oidc_client_secret_file=/run/secrets/moot/oidc-secret')
if helm template moot "$chart" --set host="$host" "${login[@]}" >/dev/null 2>&1; then fail 'accepted a missing secretName'; fi

# Settings are text, including a size given as a number of bytes.
for wrong in config.log=loud 'config.log=info\,push=loud' config.log=pish=debug 'config.log=info\,' \
  config.log_size=4MB config.log_size=4999999 config.log_size=100000000001 config.log_size=101GB \
  config.log_file=/var/log/moot.log config.log_file=/data/server.db config.log_file=/data/moot.lock \
  config.log_file=/data/logs/../moot.log config.log_file=/data/workspaces/1/moot.log; do
  if helm template moot "$chart" --set host="$host" --set-string "$wrong" >/dev/null 2>&1; then fail "accepted $wrong"; fi
done
for size in 5000000 5000KB '5 mb' 100GB 100000000000; do
  helm template moot "$chart" --set host="$host" --set-string "config.log_size=$size" \
    --set-string 'config.log=info\,push=debug,config.log_file=/data/logs/moot.log' >/dev/null
done
helm template moot "$chart" --set host="$host",config.log=warn,config.log_file=/data/moot.log >/dev/null

# Import the Docker job's image before the node starts. Never use a saved Kubernetes context.
mkdir "$work/images"
docker save moot:ci -o "$work/images/moot.tar"
node=$(docker run -d --privileged --tmpfs /run --tmpfs /var/run \
  -v "$work/images:/var/lib/rancher/k3s/agent/images" \
  -p 127.0.0.1:6443:6443 -p 127.0.0.1:14443:443 rancher/k3s:v1.34.3-k3s1 \
  server --node-name moot-ci --disable=traefik)
for _ in $(seq 1 60); do
  if docker exec "$node" cat /etc/rancher/k3s/k3s.yaml >"$KUBECONFIG" 2>/dev/null &&
    kubectl --request-timeout=3s get --raw=/readyz >/dev/null 2>&1; then break; fi
  sleep 2
done
kubectl --request-timeout=5s get --raw=/readyz
kubectl wait --for=create node/moot-ci --timeout=60s
kubectl wait --for=condition=Ready node/moot-ci --timeout=90s
for ns in moot monitoring; do
  kubectl create namespace "$ns"
  kubectl label namespace "$ns" pod-security.kubernetes.io/enforce=restricted
done

# Install the pinned K3s charts from the runner instead of relying on in-cluster Helm jobs.
# The CRD chart already includes the standard Gateway API v1.3.0 schema.
for name in traefik-crd traefik; do
  docker cp "$node:/var/lib/rancher/k3s/server/static/charts/$name-37.1.1+up37.1.0.tgz" "$work/$name.tgz"
done
helm install traefik-crd "$work/traefik-crd.tgz" -n kube-system --wait --timeout 2m
kubectl wait --for=condition=Established crd/httproutes.gateway.networking.k8s.io --timeout=60s
helm install traefik "$work/traefik.tgz" -n kube-system --wait --timeout 2m --set-string image.tag=3.5.1
kubectl -n kube-system rollout status deployment/traefik --timeout=60s
# ServiceLB publishes the node IP once its pod serving host port 443 is ready.
kubectl -n kube-system wait --for=jsonpath='{.status.loadBalancer.ingress[0].ip}' service/traefik --timeout=60s

# Check the HTTPRoute against the actual Gateway API schema, then switch to the cluster's Ingress controller.
options=(moot "$chart" -n moot --wait --timeout 2m --set host="$host",image=moot:ci \
  --set networkPolicy.from=kube-system,metrics.enabled=true,metrics.from=monitoring)
helm install "${options[@]}" --set gateway.name=public,gateway.namespace=gateway
kubectl -n moot get httproute moot -o json | jq -e --arg host "$host" '
  .spec | .hostnames == [$host] and (.parentRefs[0] | .name == "public" and .namespace == "gateway")
  and ([.rules[].backendRefs[] | [.name, .port]] == [["moot", 8484]])'
kubectl -n moot logs moot-0 | jq -es '
  any(.event == "server.ready") and all(.event != "server.setting" and (. | tostring | contains("/setup#") | not))'
uid() { kubectl -n moot get "$1" -o jsonpath='{.metadata.uid}'; }
claim=$(uid pvc/data-moot-0)
echo not-a-real-secret >"$work/oidc-secret"
kubectl -n moot create secret generic moot-login --from-file=oidc-secret="$work/oidc-secret"
options+=(--reset-values --set ingress.className=traefik,secretName=moot-login "${login[@]}")
helm upgrade "${options[@]}"
kubectl -n moot get ingress moot -o json | jq -e --arg host "$host" '
  .spec | .ingressClassName == "traefik" and [.rules[].host] == [$host]
  and ([.rules[].http.paths[].backend.service | [.name, .port.number]] == [["moot", 8484]])'

# Only the runner's loopback port reaches Traefik. It uses its own test certificate.
request() {
  curl -q -kfsS --noproxy '*' --connect-to "$host:443:127.0.0.1:14443" --max-time 10 \
    -H "Origin: https://$host" "https://$host/$1" "${@:2}"
}
ready() {
  request healthz --retry 45 --retry-delay 2 --retry-all-errors --retry-max-time 100 | grep -qx ok
}
ready
# Check as the service user, with the same environment, ConfigMap, Secret and disk.
[[ $(kubectl -n moot exec moot-0 -- id -u) = 10001 ]] || fail 'wrong service user'
access=$(kubectl -n moot exec moot-0 -- stat -Lc '%a:%g' /run/secrets/moot/oidc-secret)
[[ $access = 440:10001 ]] || fail 'wrong secret permissions or group'
settings=$(kubectl -n moot exec moot-0 -- moot config)
grep -Fxq '# /etc/moot/config.toml' <<<"$settings"
grep -q '^addr = "0\.0\.0\.0:8484" *# MOOT_ADDR$' <<<"$settings"
grep -q '^data = "/data" *# MOOT_DATA$' <<<"$settings"
grep -q '^# database = "sqlite" *# default$' <<<"$settings"
grep -q '^# uploads = "local" *# default$' <<<"$settings"
grep -q '^oidc_client_secret_file = "/run/secrets/moot/oidc-secret" *# line ' <<<"$settings"
[[ $settings != *not-a-real-secret* ]] || fail 'config printed the login secret'
request api/v1/server.info --json '{}' | jq -e '.provider == "Stroopwafel ID"'
link=$(kubectl -n moot exec moot-0 -- moot setup-link)
[[ $link == "https://$host/setup#"?* ]] || fail 'wrong setup address'
# Use the same software passkey as the browser tests. No link, challenge or cookie goes to the log.
jq -n --arg token "${link#*#}" '{token: $token, workspace_name: "Stroopwafel", workspace_address: "stroopwafel", handle: "sanne", name: "Sanne"}' |
  request api/v1/setup.start --json @- |
  node --input-type=module -e '
    import { readFileSync } from "node:fs";
    import { Passkey } from "./crates/moot-web/ui/e2e/passkey.ts";
    const { input } = Passkey.make(JSON.parse(readFileSync(0, "utf8")), process.argv[1]);
    console.log(JSON.stringify(input));' "https://$host" |
  request api/v1/setup.finish --json @- -c "$work/session" | jq -e '.workspace.address == "stroopwafel"'
message=$(request stroopwafel/api/v1/message.send -b "$work/session" --json '{"channel":"general","text":"Still here"}' | jq -er .id)
read_back() {
  ready
  request stroopwafel/api/v1/message.show -b "$work/session" --json "{\"message_id\":$message}" | jq -e '.text == "Still here"'
}

# A settings change alone must roll the pod. Losing the replacement must not lose the message either.
first=$(uid pod/moot-0)
helm upgrade "${options[@]}" --set-string config.log_slow=2s
second=$(uid pod/moot-0)
[[ $second != "$first" ]] || fail 'the config change did not restart moot'
read_back
kubectl -n moot delete pod moot-0 --timeout=60s
kubectl -n moot wait --for=create pod/moot-0 --timeout=60s
kubectl -n moot wait --for=condition=Ready pod/moot-0 --timeout=90s
[[ $(uid pod/moot-0) != "$second" ]] || fail 'the pod was not replaced'
read_back
link=$(kubectl -n moot exec moot-0 -- moot sign-in-link sanne)
[[ $link == "https://$host/link#"?* ]] || fail 'wrong sign-in address'

# The gateway namespace can reach the same Service, but not its Prometheus port.
for ns in monitoring kube-system; do
  kubectl -n "$ns" create -f deploy/helm/ci/probe.yaml
  kubectl -n "$ns" wait --for=condition=Ready pod/probe --timeout=90s
done
# Use the Service IP so a DNS timeout cannot count as a denial.
service=$(kubectl -n moot get service moot -o jsonpath='{.spec.clusterIP}')
probe() { kubectl -n "$1" exec probe -- curl -q -fsS --noproxy '*' --max-time 5 "http://$service:$2"; }
probe monitoring 9464/metrics | grep '^# TYPE moot_wrong gauge$'
probe kube-system 8484/healthz | grep -qx ok
status=0
probe kube-system 9464/metrics >/dev/null || status=$?
[[ $status = 7 || $status = 28 ]] || fail "expected metrics to be unreachable, curl exited $status"
probe monitoring 9464/metrics | grep '^# TYPE moot_wrong gauge$'

helm uninstall moot -n moot --wait --timeout 90s
[[ $(uid pvc/data-moot-0) = "$claim" ]] || fail 'uninstall did not keep the claim'
