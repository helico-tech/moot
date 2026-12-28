#!/usr/bin/env bash
# Only in the Linux CI job, in a private mount namespace. No account, even for status.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} = true ]]
program=$1
work=$(mktemp -d)
data=$work/data
state=$data/server.state
cleanup() {
  if [[ -n ${pid:-} ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
  fi
  if mountpoint -q "$data"; then umount "$data"; fi
  rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "full data: $*" >&2; exit 1; }
status() { env -i HOME="$work" "$program" status --data "$data" >"$work/status"; }
probe() {
  curl -q -sS --noproxy '*' --max-time 5 -w ' %{http_code}' "http://$address/$1"
}
# The server checks once a minute. It can answer from memory just before it saves the report.
wait_for_check() {
  local until=$((SECONDS + 80))
  while (( SECONDS < until )); do
    [[ $(probe healthz) = 'ok 200' ]] || fail "the server stopped answering /healthz"
    if [[ $(probe healthz/full) = "$1" ]] && status && grep -q "^$2:" "$work/status"; then
      [[ $(stat -c '%i %s %a' "$state") = "$inode 16384 600" ]] || fail "server.state was not kept in place"
      return 0
    fi
    sleep 1
  done
  fail "expected /healthz/full to say '$1' and the saved report to say $2"
}

mkdir "$data"
mount -t tmpfs -o size=16M,mode=0700,nosuid,nodev,noexec tmpfs "$data"
env -i HOME="$work" "$program" serve --data "$data" --addr 127.0.0.1:0 --log-format json > /dev/null 2>"$work/log" &
pid=$!
until=$((SECONDS + 15))
until grep -Fq server.ready "$work/log"; do
  kill -0 "$pid" 2>/dev/null || fail "moot stopped before it was ready"
  (( SECONDS < until )) || fail "moot did not start"
  sleep 0.1
done
address=$(jq -r 'select(.event == "server.ready") | .address' "$work/log")
[[ $address =~ ^127\.0\.0\.1:[1-9][0-9]*$ ]] || fail "not listening on loopback"
inode=$(stat -c %i "$state")
# A small disk is low even when empty. Only a full one should fail the probe.
wait_for_check 'ok 200' disk_low

if LC_ALL=C dd if=/dev/zero of="$data/fill" bs=4096 count=4097 2>"$work/dd"; then
  fail "the tmpfs did not fill"
fi
grep -q 'No space left on device' "$work/dd" || fail "could not fill the tmpfs"
# status checks the disk itself, without waiting for the server's next report.
status
grep -q '^The disk is full\.' "$work/status" || fail "status missed the full disk"
wait_for_check 'not well 503' disk_full

rm "$data/fill"
status
grep -q '^Disk now: [1-9]' "$work/status" || fail "status missed the free space"
wait_for_check 'ok 200' disk_low

kill -9 "$pid"
wait "$pid" 2>/dev/null || true
unset pid
status
grep -q '^disk_low:' "$work/status" || fail "status lost the last report after a kill"

echo "smoke test passed: full data disk"
