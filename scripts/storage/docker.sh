#!/usr/bin/env bash
# Disposable Linux Docker host only. Nothing here needs a cloud account or a published port.
set -euo pipefail
cd "$(dirname "$0")/../.."
box=$(mktemp -d)
name=moot-storage-$(openssl rand -hex 6)
cleanup() {
  docker rm -fv "$name-tests" "$name-tls" "$name-s3" "$name-azure" >/dev/null 2>&1 || :
  docker network rm "$name" >/dev/null 2>&1 || :
  docker image rm "$name" >/dev/null 2>&1 || :
  rm -rf "$box"
}
trap cleanup EXIT

# Cargo embeds the absolute binary path in the CLI harness. Mount just those three executables.
for suite in cli it; do
  cargo test --workspace --locked --no-run --test "$suite" --message-format=json |
    jq -er --arg suite "$suite" 'select(.target.name == $suite and .executable != null) | .executable' >"$box/$suite"
done
binary=$(realpath target/debug/moot)
s3=s3.us-east-1.amazonaws.com
azure=mootstorage.blob.core.windows.net
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=moot-test-ca \
  -keyout "$box/ca.key" -out "$box/ca.crt" 2>/dev/null
openssl req -new -newkey rsa:2048 -nodes -subj /CN=moot-test \
  -keyout "$box/server.key" -out "$box/server.csr" 2>/dev/null
openssl x509 -req -in "$box/server.csr" -CA "$box/ca.crt" -CAkey "$box/ca.key" -days 1 \
  -extfile <(echo "subjectAltName=DNS:$s3,DNS:$azure") -out "$box/server.crt"
docker build -t "$name" - <<'EOF'
FROM postgres:17-trixie
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl procps openssl python3 && rm -rf /var/lib/apt/lists/*
EOF
# The test network has no route to real providers. Credentials exist only for these containers.
docker network create --internal "$name" >/dev/null
secret=$(openssl rand -hex 24)
key=$(openssl rand -base64 32)
docker run -d --name "$name-s3" --network "$name" --network-alias rustfs \
  -e RUSTFS_ACCESS_KEY=moot-test -e RUSTFS_SECRET_KEY="$secret" \
  rustfs/rustfs:1.1.0@sha256:2b7ab5b97481d4670de29826b09999ec809ad94e1825cec39642023477742620 >/dev/null
docker run -d --name "$name-azure" --network "$name" --network-alias azurite \
  -e AZURITE_ACCOUNTS="mootstorage:$key" mcr.microsoft.com/azure-storage/azurite:3.35.0 \
  azurite-blob --silent --blobHost 0.0.0.0 >/dev/null
docker run -d --name "$name-tls" --network "$name" --network-alias "$s3" --network-alias "$azure" \
  -v "$PWD/scripts/storage/nginx.conf:/etc/nginx/conf.d/default.conf:ro" \
  -v "$box/server.key:/server.key:ro" -v "$box/server.crt:/server.crt:ro" nginx:1.28-alpine >/dev/null
docker run --name "$name-tests" --network "$name" --entrypoint bash \
  -v "$box/ca.crt:/usr/local/share/ca-certificates/moot-test.crt:ro" \
  -v "$binary:$binary:ro" -v "$(<"$box/cli"):/cli:ro" -v "$(<"$box/it"):/it:ro" \
  -v "$PWD/scripts/test-postgres.sh:/postgres:ro" -v "$PWD/scripts/storage/test.sh:/test.sh:ro" \
  -v "$PWD/scripts/storage/azurite-sas.py:/azurite-sas.py:ro" \
  -e AWS_SECRET_ACCESS_KEY="$secret" -e AZURE_STORAGE_ACCOUNT_KEY="$key" \
  "$name" -ec 'update-ca-certificates >/dev/null; exec gosu postgres bash /test.sh'
