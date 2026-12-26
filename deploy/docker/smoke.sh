#!/usr/bin/env bash
# Starts an image the strict way (read-only, one volume) and checks that it works and keeps its data.
#   deploy/docker/smoke.sh moot:ci
set -euo pipefail
image="$1"
name="moot-smoke-$$"
cleanup() {
  status=$?
  [ "$status" -eq 0 ] || docker logs "$name" || true
  docker rm --force "$name" > /dev/null 2>&1 || true
  docker volume rm "$name" > /dev/null 2>&1 || true
}
trap cleanup EXIT

wait_healthy() {
  for _ in $(seq 1 60); do
    [ "$(docker inspect --format '{{.State.Health.Status}}' "$name")" = healthy ] && return 0
    sleep 1
  done
  echo "not healthy after 60 seconds" >&2
  return 1
}

docker run --detach --name "$name" --read-only --tmpfs /tmp --volume "$name:/data" \
  --publish 127.0.0.1::8484 "$image"
wait_healthy
url="http://localhost:$(docker port "$name" 8484/tcp | head -1 | sed 's/.*://')"   # a page at 127.0.0.1 goes to localhost
page="$(curl --fail --silent --show-error "$url/")"
grep --quiet '<div id="root">' <<< "$page"   # the web app is inside
curl --fail --silent --show-error -H 'content-type: application/json' -d '{}' "$url/api/v1/server.info"
docker exec "$name" moot --version
docker exec "$name" test -f /data/server.db

docker restart --time 30 "$name" > /dev/null   # and it starts on its own data
wait_healthy
echo "smoke test passed: $image"
