#!/usr/bin/env bash
# Only in the Linux CI job, in a private mount namespace. Fill the log disk, not the data disk.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} = true ]]
work=$(mktemp -d)
disk=$work/disk
log=$disk/moot.log
err=$work/stderr
cleanup() {
  if [[ -n ${pid:-} ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
  fi
  if mountpoint -q "$disk"; then umount "$disk"; fi
  rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "full log: $*" >&2; exit 1; }
wait_for() {
  local until=$((SECONDS + $3))
  until grep -Fq "$1" "$2" 2>/dev/null; do
    kill -0 "$pid" 2>/dev/null || fail "moot stopped while waiting for $1"
    (( SECONDS < until )) || fail "did not see $1 in $2"
    sleep 0.1
  done
}

mkdir "$disk"
mount -t tmpfs -o size=1M,mode=0700,nosuid,nodev,noexec tmpfs "$disk"
env -i HOME="$work" "$1" serve --data "$work/data" --addr 127.0.0.1:0 \
  --log debug --log-format json --log-slow off --log-size 5MB --log-file "$log" >/dev/null 2>"$err" &
pid=$!
wait_for server.ready "$log" 15
address=$(jq -r 'select(.event == "server.ready") | .address' "$log")
[[ $address =~ ^127\.0\.0\.1:[1-9][0-9]*$ ]] || fail "not listening on loopback"
request() {
  curl -q -fsS --noproxy '*' --max-time 5 -o /dev/null -w '%header{x-request-id}\n' "http://$address/healthz"
}

# The outage can begin with a line of moot's own, as soon as the disk is full.
start=$(date -u +%FT%T.%3NZ)
# Writes can still use the end of the last allocated page. One line will cross its edge.
if LC_ALL=C dd if=/dev/zero of="$disk/fill" bs=4096 count=257 2>"$work/dd"; then
  fail "the tmpfs did not fill"
fi
grep -q 'No space left on device' "$work/dd" || fail "could not fill the tmpfs"
for _ in {1..260}; do request; done >"$work/ids"
wait_for "$(tail -1 "$work/ids")" "$err" 10
full=$(date -u +%FT%T.%3NZ)
# Check before the next open can repair a short write.
if [[ -s $log ]]; then
  jq -Rse 'endswith("\n") and (split("\n")[:-1] | all(fromjson | type == "object"))' "$log" >/dev/null ||
    fail "a broken line on the full disk"
fi
rm "$disk/fill"

# The writer retries once a minute, even without another request.
wait_for server.log_away "$log" 80
last=$(request)
wait_for "$last" "$log" 10
kill "$pid"
wait "$pid"
unset pid

# Parse each physical line separately. Include the old file if the month just changed.
if [[ -f $log.1 ]]; then cat "$log.1"; fi >"$work/all"
cat "$log" >>"$work/all"
jq -ne --rawfile file "$work/all" --rawfile err "$err" --rawfile ids "$work/ids" \
  --arg start "$start" --arg full "$full" --arg last "$last" '
  def lines: if endswith("\n") then split("\n")[:-1] else error("unfinished line") end;
  def requests: map(select(.event == "http.request") | .request);
  ($file | lines | map(fromjson)) as $log |
  ($err | lines) as $stderr |
  ($stderr[1:] | map(fromjson)) as $fallback |
  if ($stderr[0] | startswith("Cannot write the log file.")) | not then error("no warning") end |
  if ($fallback | requests | length) <= 200 then error("not enough requests on stderr") end |
  ($log | map(.event) | indices("server.log_away")) as $markers |
  if ($markers | length) != 1 then error("expected one recovery") end |
  $markers[0] as $at |
  ($log[$at].since | sub(" "; "T")) as $since |
  if $since < $start or $since > $full then error("wrong outage time: \($since)") end |
  if (($log[:$at] + $fallback) | requests) != ($ids | lines) then error("missing or broken request") end |
  if $log[$at+1:$at+201] != $fallback[-200:] then error("did not replay the last 200 lines in order") end |
  if ($log[$at+201:] | requests) != [$last] then error("unexpected requests after replay") end |
  true' >/dev/null

echo "smoke test passed: full log disk"
