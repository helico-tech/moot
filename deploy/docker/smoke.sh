#!/usr/bin/env bash
# Disposable GitHub Linux runners only: the owner on a file mount must be the one on the host.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_OS:-} == Linux ]] || { echo 'Run only in the Linux Docker job.' >&2; exit 1; }
image="$1"
work="$(mktemp -d)"
name="moot-smoke-${work##*/}"
cleanup() {
  status=$?
  [ "$status" -eq 0 ] || docker logs "$name" || true
  docker rm --force "$name" > /dev/null 2>&1 || true
  docker volume rm "$name" > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "smoke: $*" >&2; exit 1; }
strict=(--read-only --tmpfs /tmp --volume "$name:/data")
wait_healthy() {
  for _ in $(seq 1 60); do
    [ "$(docker inspect --format '{{.State.Health.Status}}' "$name")" = healthy ] && return 0
    sleep 1
  done
  echo "not healthy after 60 seconds" >&2
  return 1
}
# In the place of the one before, with the same data. The arguments: options of docker, the image, and what it runs.
start() {
  docker rm --force "$name" > /dev/null 2>&1 || true
  docker run --detach --name "$name" "${strict[@]}" --publish 127.0.0.1::8484 "$@"
  wait_healthy
  url="http://localhost:$(docker port "$name" 8484/tcp | head -1 | sed 's/.*://')"   # a page at 127.0.0.1 goes to localhost
}
# It must end by itself with exit code 2, and this line.
refuses() {
  local line="$1" said status=0
  shift
  said="$(docker run --rm "${strict[@]}" "$@" 2>&1)" || status=$?
  [ "$status" -eq 2 ] || fail "exit code $status: $said"
  grep --quiet --fixed-strings "$line" <<< "$said" || fail "$said"
}
# What it says of itself. Asked at an address that is not its own, it names its own.
says() {
  local info
  info="$(curl --fail --silent --show-error -H 'Host: other.example' -H 'content-type: application/json' -d '{}' "$url/api/v1/server.info")"
  grep --quiet --fixed-strings "$1" <<< "$info" || fail "$info does not say $1"
}
logs() { docker logs "$name" 2>&1 | grep --fixed-strings "$1" || fail "the log does not say: $1"; }

# ---- As it is
start "$image"
page="$(curl --fail --silent --show-error "$url/")"
grep --quiet '<div id="root">' <<< "$page"   # the web app is inside
curl --fail --silent --show-error -H 'content-type: application/json' -d '{}' "$url/api/v1/server.info"
docker exec "$name" moot --version
docker exec "$name" test -f /data/server.db
logs 'place="data in /data"'

docker restart --time 30 "$name" > /dev/null   # and it starts on its own data
wait_healthy

# ---- The image pins the port and data folder even when the file says otherwise.
cat > "$work/config.toml" << 'EOF'
url = "https://chat.example.com"
addr = "127.0.0.1:9000"
data = "/elsewhere"
EOF
chmod 644 "$work/config.toml"
start --volume "$work/config.toml:/etc/moot/config.toml:ro" "$image"
says '"open_url":"https://chat.example.com"'
logs "settings in /etc/moot/config.toml, data in /data"
settings="$(docker exec "$name" moot config)"
grep --quiet '^url = "https://chat.example.com" *# line 1$' <<< "$settings" || fail "$settings"
grep --quiet '^data = "/data" *# MOOT_DATA$' <<< "$settings" || fail "$settings"
grep --quiet '^addr = "0.0.0.0:8484" *# MOOT_ADDR$' <<< "$settings" || fail "$settings"
link="$(docker exec "$name" moot setup-link)"
[[ "$link" = https://chat.example.com/setup#* ]] || fail "no setup link: $link"
# The same file by its name.
start --volume "$work/config.toml:/config/moot.toml:ro" "$image" serve --config /config/moot.toml
says '"open_url":"https://chat.example.com"'
logs "settings in /config/moot.toml, data in /data"
docker rm --force "$name" > /dev/null

# ---- With a wrong one
echo 'ur1 = "https://chat.example.com"' > "$work/wrong.toml"
chmod 644 "$work/wrong.toml"
refuses '/etc/moot/config.toml, line 1: "ur1" is no setting. Did you mean url?' \
  --volume "$work/wrong.toml:/etc/moot/config.toml:ro" "$image"

# ---- With a secret, which compose mounts as it is on the machine
cat >> "$work/config.toml" << 'EOF'
oidc_issuer = "https://id.example.com"
oidc_client_id = "moot"
oidc_client_secret_file = "/run/secrets/oidc-secret"
oidc_name = "Stroopwafel ID"
EOF
echo not-a-real-secret > "$work/oidc-secret"
chmod 600 "$work/oidc-secret"
secret=(--volume "$work/config.toml:/etc/moot/config.toml:ro" --volume "$work/oidc-secret:/run/secrets/oidc-secret:ro")
unreadable="moot cannot read /run/secrets/oidc-secret. It runs as the user moot (10001). Give the file to that user."
refuses "$unreadable" "${secret[@]}" "$image" config
refuses "$unreadable" "${secret[@]}" "$image" serve
docker run --rm --user 0 --entrypoint sh --volume "$work:/w" "$image" -c 'chown 10001 /w/oidc-secret && chmod 400 /w/oidc-secret'
settings="$(docker run --rm "${strict[@]}" "${secret[@]}" "$image" config)"
grep --quiet '^oidc_client_secret_file = "/run/secrets/oidc-secret" *# line ' <<< "$settings" || fail 'missing secret path'
[[ $settings != *not-a-real-secret* ]] || fail 'config printed the secret'
start "${secret[@]}" "$image"
says '"provider":"Stroopwafel ID"'

echo "smoke test passed: $image"
