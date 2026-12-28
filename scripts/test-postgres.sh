#!/usr/bin/env bash
# Run one command against a fresh PostgreSQL 17, e.g. scripts/test-postgres.sh psql -X -c 'SELECT 1'.
set -euo pipefail

if [ "$#" -eq 0 ]; then
  echo 'usage: scripts/test-postgres.sh command [args...]' >&2
  exit 2
fi
if ! initdb=$(type -P initdb); then
  echo 'test-postgres: put PostgreSQL 17 bin on PATH' >&2
  exit 1
fi
bin=$(dirname "$initdb")

# Keep the socket name short even on macOS, where TMPDIR can be long.
umask 077
work=$(mktemp -d /tmp/moot-pg.XXXXXXXXXX)
cluster() {
  env -i PATH="$PATH" HOME="$work" LC_ALL=C "$@"
}
ctl() {
  cluster "$bin/pg_ctl" -s -D "$work/data" -w "$@"
}
cleanup() {
  trap '' HUP INT TERM
  if [ -f "$work/data/postmaster.pid" ] && ! ctl stop -m fast; then
    echo "test-postgres: could not stop PostgreSQL; kept $work" >&2
    exit 1
  fi
  rm -rf "$work"
}
child=
interrupt() {
  if [ -n "$child" ]; then
    kill "$child" 2>/dev/null || true
  fi
  exit "$1"
}
trap cleanup EXIT
trap 'interrupt 129' HUP
trap 'interrupt 130' INT
trap 'interrupt 143' TERM

if [[ $(cluster "$initdb" --version) != 'initdb (PostgreSQL) 17.'* ]]; then
  echo 'test-postgres: put PostgreSQL 17 bin on PATH' >&2
  exit 1
fi

# Keep the build tools, not the caller's database settings or home files.
for name in "${!PG@}" "${!PSQL@}" "${!POSTGRES@}" "${!MOOT_@}" "${!XDG_@}"; do
  unset "$name"
done
unset DATABASE_URL
if [ -n "${HOME:-}" ]; then
  export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
fi
export HOME="$work/home" XDG_RUNTIME_DIR="$work/run"
export XDG_CONFIG_HOME="$HOME/.config" XDG_CACHE_HOME="$HOME/.cache"
export XDG_DATA_HOME="$HOME/.local/share" XDG_STATE_HOME="$HOME/.local/state"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME"
export PATH="$bin:$PATH" PGHOST="$work" PGPORT=5432 PGUSER=postgres PGDATABASE=postgres
export PGPASSFILE="$HOME/.pgpass" PGSERVICEFILE="$HOME/.pg_service.conf" PGSYSCONFDIR="$HOME"
export PSQLRC=/dev/null PSQL_HISTORY=/dev/null PGSSLMODE=disable PGGSSENCMODE=disable

cluster "$initdb" -D "$work/data" -U "$PGUSER" --no-locale --encoding=UTF8 \
  --auth-local=trust --auth-host=reject >/dev/null
# Don't interrupt pg_ctl between forking the server and writing postmaster.pid.
if ! (
  trap '' HUP INT TERM
  ctl start -l "$work/server.log" -o "-h '' -k $PGHOST -p $PGPORT -c unix_socket_permissions=0700"
); then
  cat "$work/server.log" >&2
  exit 1
fi

# Waiting on a child lets a signal to the wrapper interrupt the wait and run cleanup.
"$@" <&0 &
child=$!
wait "$child"
