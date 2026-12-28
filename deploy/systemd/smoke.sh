#!/usr/bin/env bash
# Installs moot with systemd as the head of moot.service says, changes its settings, and does the same with the unit of 0.5.0.
# It needs a Linux where moot was never installed, and removes what it made:
#   sudo deploy/systemd/smoke.sh target/debug/moot
set -euo pipefail
program="$(realpath "$1")"
here="$(cd "$(dirname "$0")" && pwd)"
unit=/etc/systemd/system/moot.service
file=/etc/moot/config.toml
made=(/usr/local/bin/moot "$unit" /etc/moot /etc/moot.env /var/lib/moot /var/lib/private/moot)

[ "$(id -u)" -eq 0 ] || { echo "smoke: run it with sudo" >&2; exit 1; }
for one in "${made[@]}"; do
  [ ! -e "$one" ] || { echo "smoke: $one is there already, so this machine has a moot" >&2; exit 1; }
done
if [[ ${GITHUB_ACTIONS:-} = true ]]; then
  unshare --mount --propagation private bash "$here/smoke/full-log.sh" "$program"
  unshare --mount --propagation private bash "$here/smoke/full-data.sh" "$program"
fi
work="$(mktemp -d)"
cleanup() {
  status=$?
  [ "$status" -eq 0 ] || { systemctl status --no-pager moot; journalctl --no-pager --unit moot --output cat; } || true
  cd /
  systemctl disable --now moot 2> /dev/null || true
  rm -rf "$work" "${made[@]}"
  systemctl daemon-reload
}
trap cleanup EXIT

fail() { echo "smoke: $*" >&2; exit 1; }
is() { [ "$1" = "$2" ] || fail "\"$1\" is not \"$2\""; }
show() { systemctl show --property "$1" --value moot; }
log() { journalctl --sync; journalctl --no-pager --unit moot --output cat; }
wait_until_it_answers() {
  for _ in $(seq 1 60); do
    [ "$(curl --silent http://localhost:8484/healthz || true)" != ok ] || return 0
    sleep 0.5
  done
  fail "it does not answer"
}
# systemd refuses the sixth start in 10 seconds, and counts from zero after this.
restart() {
  systemctl reset-failed moot || true
  systemctl restart moot
  wait_until_it_answers
}
# What the service says of itself. Asked at an address that is not its own, it names its own.
says() {
  local info
  info="$(curl --fail --silent --show-error -H 'Host: other.example' -H 'content-type: application/json' -d '{}' \
    http://127.0.0.1:8484/api/v1/server.info)"
  grep --quiet --fixed-strings "$1" <<< "$info" || fail "$info does not say $1"
}
# The service and a command in a terminal mean the same moot, at this address.
both_are_at() {
  local link
  says "\"open_url\":\"$1\""
  link="$(moot setup-link)"
  is "${link%#*}" "$1/setup"
}

# ---- The head of the unit, line by line, as somebody types it
install -m 755 "$program" "$work/moot"
cp "$here/moot.service" "$work/"
cd "$work"
last=""
while IFS= read -r line; do
  echo "+ $line"
  last="$(sh -ec "$line" < /dev/null)"
  [[ "$line" != systemctl* ]] || wait_until_it_answers
done < <(sed -n '/^#   install/,/^#$/s/^#   //p' moot.service)
[[ "$last" = https://chat.example.com/setup#* ]] || fail "no setup link: $last"
both_are_at https://chat.example.com
test -f /var/lib/moot/server.db
log | grep --fixed-strings "settings in $file, data in /var/lib/moot"
# A usual start has nothing to complain about.
! log | grep -E 'counts, and not|is no setting|Everybody on this machine' || fail "it warns"

# ---- A change, with the line of the head for that
change="$(sed -n 's/^# After a change: *//p' moot.service)"
sed -i 's/chat/talk/' "$file"
sh -ec "$change"
wait_until_it_answers
both_are_at https://talk.example.com

# ---- A wrong one: that line leaves alone what runs, and a plain restart ends, once
echo 'ur1 = "https://chat.example.com"' >> "$file"
process="$(show MainPID)"
status=0
sh -ec "$change" || status=$?
is "$status" 2
is "$(show MainPID)" "$process"
wait_until_it_answers
systemctl reset-failed moot || true
systemctl restart moot
# systemd would wait 5 seconds, and call that "activating", if it meant to start it again.
for _ in $(seq 1 20); do
  [ "$(show ActiveState)" != failed ] || break
  sleep 0.2
done
is "$(show ActiveState) $(show ExecMainStatus) $(show NRestarts)" "failed 2 0"
log | grep --fixed-strings "$file, line 3: \"ur1\" is no setting. Did you mean url?"

# ---- A secret that only root can read
sed -i '$d' "$file"
cat >> "$file" << 'EOF'
oidc_issuer = "https://id.example.com"
oidc_client_id = "moot"
oidc_client_secret_file = "/run/credentials/moot.service/oidc"
oidc_name = "Harbour ID"
EOF
(umask 077 && echo not-a-real-secret > /etc/moot/oidc-secret)
sed -i 's/^#LoadCredential=/LoadCredential=/' "$unit"
systemctl daemon-reload
restart
says '"provider":"Harbour ID"'
moot config > /dev/null # as root, and also when it may not look into the folder with the secret
! log | grep not-a-real-secret || fail "the secret is in the log"

# ---- The unit of 0.5.0 as it is, with this program and the data that is there
rm -r /etc/moot
install -m 644 "$here/smoke/0.5.0.service" "$unit"
echo MOOT_URL=https://env.example.com > /etc/moot.env
systemctl daemon-reload
restart
says '"open_url":"https://env.example.com"'
# Somebody makes the file, and forgets the variable. It counts, and moot says so.
install -d /etc/moot
printf '%s\n' 'data = "/var/lib/moot"' 'url = "https://file.example.com"' > "$file"
restart
says '"open_url":"https://env.example.com"'
log | grep --fixed-strings "MOOT_URL counts, and not url in line 2 of $file."
rm /etc/moot.env
restart
both_are_at https://file.example.com

echo "smoke test passed: systemd"
