#!/usr/bin/env bash
# Installs moot with systemd as the head of moot.service says, changes its settings, and does the same with the unit of 0.5.0.
# Only on a disposable Linux runner where moot was never installed. It removes what it made:
#   sudo --preserve-env=GITHUB_ACTIONS deploy/systemd/smoke.sh target/debug/moot
set -euo pipefail
program="$(realpath "$1")"
here="$(cd "$(dirname "$0")" && pwd)"
unit=/etc/systemd/system/moot.service
file=/etc/moot/config.toml
made=(/usr/local/bin/moot /usr/local/bin/moot-admin "$unit" "$unit.d" /etc/moot /etc/moot.env /var/lib/moot /var/lib/private/moot)

[ "$(id -u)" -eq 0 ] || { echo "smoke: run it with sudo" >&2; exit 1; }
for one in "${made[@]}"; do
  [[ ! -e $one && ! -L $one ]] || { echo "smoke: $one is there already, so this machine has a moot" >&2; exit 1; }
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
    [ "$(curl --silent --max-time 2 http://localhost:8484/healthz || true)" != ok ] || return 0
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
  link="$(MOOT_DATABASE=postgres MOOT_URL=https://shell.example.com moot-admin setup-link)"
  [[ $link = "$1/setup#"?* ]] || fail "wrong setup link"
}
# Run the actual commands. Don't print any links, settings or credentials on failure.
refuses() {
  local expected=$1 status=0
  shift
  moot-admin "$@" > out 2> why || status=$?
  [[ $status != 0 && ! -s out ]] || fail "unexpected success or output from $1"
  if [[ $expected != any ]]; then is "$status" "$expected"; fi
  ! grep -q 'not-a-real-' why || fail "secret in error"
}
# Exit 2 is final. If systemd meant to try again it would say "activating" for five seconds.
wrong_start() {
  systemctl reset-failed moot || true
  systemctl restart moot
  for _ in $(seq 1 20); do
    [ "$(show ActiveState)" != failed ] || break
    sleep 0.2
  done
  is "$(show ActiveState) $(show ExecMainStatus) $(show NRestarts)" "failed 2 0"
}

# ---- The head of the unit, line by line, as somebody types it
install -m 755 "$program" "$work/moot"
cp "$here/moot.service" "$here/moot-admin" "$work/"
cd "$work"
last=""
while IFS= read -r line; do
  echo "+ $line"
  last="$(sh -ec "$line" < /dev/null)"
done < <(sed -n '/^#   install/,/^#$/s/^#   //p' moot.service)
[[ "$last" = https://chat.example.com/setup#?* ]] || fail "no setup link"
both_are_at https://chat.example.com
refuses 1 setup-link --database sqlite
refuses 1 sign-in-link --help
refuses 4 sign-in-link daan
grep -q 'nobody called @daan' why
test -f /var/lib/moot/server.db
is "$(stat -Lc %a /var/lib/moot) $(stat -c %a /etc/moot.env)" "700 600"
database="$(stat -c %i /var/lib/moot/server.db)"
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
wrong_start
log | grep --fixed-strings "$file, line 2: \"ur1\" is no setting. Did you mean url?"
sed -i '$d' "$file"

# Neither missing file may silently change the backend or the address.
mv "$file" saved
refuses 2 config
refuses 2 setup-link
wrong_start
mv saved "$file"
mv /etc/moot.env saved
refuses any config
refuses any setup-link
systemctl reset-failed moot || true
systemctl start moot || true
log | grep -Ei 'environment file|/etc/moot\.env'
is "$(show MainPID)" 0
systemctl stop moot
mv saved /etc/moot.env

# ---- A secret that only root can read. Validation needs the same mount and identity as serve.
cat >> "$file" << 'EOF'
oidc_issuer = "https://id.example.com"
oidc_client_id = "moot"
oidc_name = "Stroopwafel ID"
oidc_client_secret_file = "/etc/moot/oidc-secret"
EOF
(umask 077 && echo not-a-real-secret > /etc/moot/oidc-secret)
refuses 2 config
grep -q 'cannot read /etc/moot/oidc-secret' why
wrong_start
log | grep -F 'cannot read /etc/moot/oidc-secret'
sed -i '$d' "$file"
sed -i -e 's/^#LoadCredential=oidc:/LoadCredential=oidc:/' -e 's/^#Environment=MOOT_OIDC/Environment=MOOT_OIDC/' "$unit"
echo MOOT_URL=https://service.example.com > /etc/moot.env
systemctl daemon-reload
moot-admin config > out
grep -q '^oidc_client_secret_file = "/run/credentials/moot-admin-.*\.service/oidc"' out
! grep -q 'not-a-real-' out || fail "secret in config"
restart
says '"provider":"Stroopwafel ID"'
both_are_at https://service.example.com
mv /etc/moot/oidc-secret saved
refuses any config
mv saved /etc/moot/oidc-secret

# ---- A database selected only by systemd, with an existing SQLite alongside it.
# Check a well-formed URL offline, then break it before any command could connect.
sed -i -e 's/^#LoadCredential=postgres:/LoadCredential=postgres:/' -e 's/^#Environment=MOOT_POSTGRES/Environment=MOOT_POSTGRES/' "$unit"
echo MOOT_DATABASE=postgres >> /etc/moot.env
(umask 077 && echo 'postgresql://moot:not-a-real-password@db.example.invalid/team' > /etc/moot/postgres-url)
systemctl daemon-reload
MOOT_DATABASE=sqlite moot-admin config > out
grep -q '^database = "postgres" .*# MOOT_DATABASE' out
grep -q '^postgres_url_file = "/run/credentials/moot-admin-.*\.service/postgres"' out
! grep -q 'not-a-real-' out || fail "secret in config"
echo 'not-a-real-password' > /etc/moot/postgres-url
refuses 2 config
grep -q MOOT_POSTGRES_URL why
refuses 2 setup-link
grep -q MOOT_POSTGRES_URL why
refuses 2 sign-in-link daan
grep -q MOOT_POSTGRES_URL why
wrong_start
log | grep -F MOOT_POSTGRES_URL
journalctl --sync
journalctl --no-pager -u moot -u 'moot-admin-*.service' -o cat > journal
! grep -Eq 'not-a-real-|/setup#|/link#' journal || fail "secret or link in the journal"

# ---- The unit of 0.5.0 as it is, with this program and the data that is there
rm -r /etc/moot
install -m 644 "$here/smoke/0.5.0.service" "$unit"
echo MOOT_URL=https://env.example.com > /etc/moot.env
systemctl daemon-reload
restart
says '"open_url":"https://env.example.com"'
refuses 1 config
grep -q 'matching moot.service' why
# Somebody makes the file, and forgets the variable. It counts, and moot says so.
install -d /etc/moot
printf '%s\n' 'data = "/var/lib/moot"' 'url = "https://file.example.com"' > "$file"
restart
says '"open_url":"https://env.example.com"'
log | grep --fixed-strings "MOOT_URL counts, and not url in line 2 of $file."
mv /etc/moot.env saved
restart
says '"open_url":"https://file.example.com"'

# An old service can select a different file. Both commands must keep that selection on upgrade.
echo 'url = "https://team.example.com"' > /etc/moot/team.toml
echo MOOT_CONFIG=/etc/moot/team.toml > /etc/moot.env
restart
says '"open_url":"https://team.example.com"'
install -m 644 moot.service "$unit"
systemctl daemon-reload
moot-admin config > out
grep -Fxq '# /etc/moot/team.toml' out
restart
both_are_at https://team.example.com
mv saved /etc/moot.env
restart
both_are_at https://env.example.com
is "$(stat -c %i /var/lib/moot/server.db)" "$database"
mkdir "$unit.d"
printf '%s\n' '[Service]' 'Environment=MOOT_DATABASE=postgres' > "$unit.d/custom.conf"
systemctl daemon-reload
refuses 1 setup-link
grep -q 'matching moot.service' why

echo "smoke test passed: systemd"
