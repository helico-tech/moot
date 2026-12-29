#!/usr/bin/env bash
# Makes the program to download for the kind of machine this runs on, then starts what came out. `just program` builds the
# web app first. The file: target/programs/moot-<version>-<machine>.tar.gz. docs/design/hosting.md, section 3.
set -euo pipefail
cd "$(dirname "$0")/.."

case "$(uname -sm)" in
  "Linux x86_64") machine=x86_64-linux target=x86_64-unknown-linux-musl ;;
  "Linux aarch64") machine=aarch64-linux target=aarch64-unknown-linux-musl ;;
  "Darwin arm64") machine=aarch64-macos target=aarch64-apple-darwin ;;
  *) echo "program: there is none for $(uname -sm)" >&2; exit 1 ;;
esac
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
name="moot-$version-$machine"

rustup target add "$target"
cargo build --release --locked --target "$target" -p moot

work="$(mktemp -d)"
server=""
cleanup() {
  [ -z "$server" ] || kill "$server" 2> /dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

# ---- Pack it. Everything in it is root's and has no name of whoever built it
mkdir -p "$work/in/$name" "$work/out" target/programs
install -m 755 "target/$target/release/moot" "$work/in/$name/"
install -m 644 LICENSE-MIT LICENSE-APACHE "$work/in/$name/"
owner=(--uid 0 --gid 0 --uname root --gname root) # the tar of macOS
if [ "${machine#*-}" = linux ]; then
  install -m 644 deploy/systemd/moot.service "$work/in/$name/"
  install -m 755 deploy/systemd/moot-admin "$work/in/$name/"
  owner=(--owner root:0 --group root:0)
fi
COPYFILE_DISABLE=1 tar -C "$work/in" "${owner[@]}" -czf "$work/$name.tar.gz" "$name"

# ---- Try it: what comes out of the file, not what went in
tar -C "$work/out" -xzf "$work/$name.tar.gz"
moot="$work/out/$name/moot"
if [ "${machine#*-}" = linux ]; then
  test -x "$work/out/$name/moot-admin"
  test -f "$work/out/$name/moot.service"
  headers="$(readelf --program-headers --wide "$moot")" # by itself: without readelf the script ends here
  if grep INTERP <<< "$headers"; then
    echo "program: it needs a library of the system, so it does not run on every Linux" >&2
    exit 1
  fi
fi
[ "$("$moot" --version)" = "moot $version" ]
"$moot" serve --demo --addr 127.0.0.1:0 > "$work/lines" &
server=$!
for _ in $(seq 1 60); do
  url="$(sed -n 's/^Listening on //p' "$work/lines")"
  [ -z "$url" ] || break
  sleep 0.5
done
[ "$(curl --fail --silent --show-error "$url/healthz")" = ok ]
page="$(curl --fail --silent --show-error "$url/")"
grep --quiet '<div id="root">' <<< "$page" # the web app is inside
kill "$server"
wait "$server" # it stops by itself, without an error
server=""

mv "$work/$name.tar.gz" target/programs/
echo "target/programs/$name.tar.gz"
