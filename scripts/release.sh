#!/usr/bin/env bash
# Releases a version from a clean main, on the owner's Mac: `just release 0.2.0`. It can always be run again and skips what
# is done. The steps, and what to do when one fails: docs/design/release.md, section 6.
set -euo pipefail
cd "$(dirname "$0")/.."
export GIT_TERMINAL_PROMPT=0 HOMEBREW_NO_ASK=1 # nobody is there to answer

version="${1:-}"
tag="v$version"
tap="https://github.com/helico-tech/homebrew-tap.git"
formula="helico-tech/tap/moot"
chart=deploy/helm/moot/Chart.yaml
server="http://127.0.0.1:8484"

stop() {
  echo "release: $1" >&2
  exit 1
}

step() {
  node scripts/progress.mjs now "Releasing $version: $1"
  printf '\n== %s\n' "$1"
}

wait_for() { # workflow file, commit
  local id=""
  for _ in $(seq 1 30); do
    id="$(gh run list --workflow "$1" --commit "$2" --event push --limit 1 --json databaseId --jq '.[0].databaseId // empty')"
    [ -z "$id" ] || break
    sleep 5
  done
  [ -n "$id" ] || { echo "release: no $1 run for $2" >&2; return 1; }
  gh run watch "$id" --exit-status --interval 20
}

# ci.yml passed on this very commit, on main or on a branch try/...
tested() {
  local runs # no answer is no proof
  runs="$(gh run list --workflow ci.yml --commit "$1" --event push --status success --json databaseId --jq length)" &&
    [ "${runs:-0}" -gt 0 ]
}

# All of full.yml on this commit of main: the run that passed or still goes, or else a new one.
full() {
  local id=""
  find_full() {
    gh run list --workflow full.yml --branch main --commit "$1" --json databaseId,displayTitle,status,conclusion \
      --jq 'map(select(.displayTitle == "full: all" and (.status != "completed" or .conclusion == "success")))[0].databaseId // empty'
  }
  id="$(find_full "$1")" || return 1
  if [ -z "$id" ]; then
    gh workflow run full.yml --ref main -f part=all || return 1
    for _ in $(seq 1 30); do
      sleep 5
      id="$(find_full "$1")"
      [ -z "$id" ] || break
    done
  fi
  [ -n "$id" ] || { echo "release: no full.yml run for $1" >&2; return 1; }
  gh run watch "$id" --exit-status --interval 20
}

# ---- 1. Check
# One line for the first thing that is wrong, and then the panel's file is again as it was.
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || stop "a version is X.Y.Z, not \"$version\""
milestone="$(jq -r --arg v "$version" '.milestones[] | select(.version == $v) | .id' work/progress.json)"
[ -n "$milestone" ] || stop "no milestone has the version $version"
[ "$(git branch --show-current)" = main ] || stop "the branch is not main"
tags="$(git ls-remote --tags --refs origin 'v*' 2> /dev/null | sed 's|.*refs/tags/||' | sort -V)" || stop "cannot read the tags on GitHub"
last="$(tail -n 1 <<< "$tags")"
[ "$(printf '%s\n%s\n' "$last" "$tag" | sort -V | tail -n 1)" = "$tag" ] || stop "$version is not higher than the last release, ${last#v}"

clean() { [ -z "$(git status --porcelain -- ':!work/progress.json')" ]; }

check() {
  git fetch --quiet origin main 2> /dev/null || stop "cannot read main on GitHub"
  git merge-base --is-ancestor origin/main HEAD || stop "origin/main has commits that are not here: git pull"
  clean || stop "the working tree is not clean: git status"

  if [ "$current" != "$version" ]; then
    [ -n "$(awk '/^## /{on = ($2 == "Unreleased"); next} on' CHANGELOG.md | tr -d '[:space:]')" ] ||
      stop "CHANGELOG.md has nothing under Unreleased"
  fi

  local open gate
  open="$(jq -r --arg m "$milestone" '.milestones[] | select(.id == $m) | .stories[]
    | select(.status != "done" and .release != true) | .id' work/progress.json | paste -sd ' ' -)"
  [ -z "$open" ] || stop "not done yet: $open"
  for gate in design security; do
    [ "$(jq -r --arg m "$milestone" --arg g "$gate" '.milestones[] | select(.id == $m) | .gates[$g]' work/progress.json)" = pass ] ||
      stop "the gate $gate of $milestone is not \"pass\""
  done

  gh auth status --hostname github.com > /dev/null 2>&1 || stop "gh is not signed in: gh auth login"
  git ls-remote "$tap" > /dev/null 2>&1 || stop "cannot read the tap, $tap"
  gh api --silent repos/helico-tech/homebrew-tap/contents/Formula/moot.rb > /dev/null 2>&1 || stop "the tap has no Formula/moot.rb"
}

gate() { # its name, then the recipes that decide it
  # MOOT_BROWSER: a script that runs a command when no other one has the browser. Only the tests wait for it, not the release.
  local name="$1" recipe
  shift
  for recipe in "$@"; do
    step "just $recipe"
    ${MOOT_BROWSER:+"$MOOT_BROWSER"} just "$recipe" || {
      node scripts/progress.mjs gate "$milestone" "$name" fail
      stop "just $recipe failed"
    }
  done
  node scripts/progress.mjs gate "$milestone" "$name" pass
}

# Whatever stops the script between a changed version and its commit: the next run has to find a clean tree.
undo() {
  git reset --quiet
  git restore -- Cargo.toml Cargo.lock CHANGELOG.md README.md "$chart" docs/openapi.json docs/api-examples.json crates/moot-web/ui/src/api/schema.gen.ts
  rm -f Cargo.toml.bak CHANGELOG.md.bak README.md.bak "$chart.bak"
  # Before the first one was released git does not know this file.
  git restore -- docs/openapi-released.json 2> /dev/null || rm -f docs/openapi-released.json
  git restore -- docs/configuration.md docs/commands.md docs/config.example.toml docs/design/settings.md
  git restore -- docs/configuration-released.json 2> /dev/null || rm -f docs/configuration-released.json
  rm -rf "crates/moot-server/tests/data/$tag" # the two databases of this version
}

if ! grep -qxF "$tag" <<< "$tags"; then
  current="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
  before="$(mktemp)"
  cp work/progress.json "$before"
  trap 'cp "$before" work/progress.json; rm -f "$before"' EXIT
  node scripts/progress.mjs now "Releasing $version: checks"
  check
  trap - EXIT
  rm -f "$before"

  # ---- 2. Test. What GitHub has tested does not run here again. Speed does: GitHub's machines are too uneven.
  if tested "$(git rev-parse HEAD)"; then
    echo "release: GitHub has tested this commit"
    gate ci
    gate e2e speed site
  else
    gate ci ci
    gate e2e e2e speed site
  fi
  clean || stop "the working tree changed while the tests ran: git status"

  # ---- 3. Set the version, 4. close the changelog section
  if [ "$current" != "$version" ]; then
    step "setting the version"
    trap undo EXIT
    sed -i.bak "/^\[workspace.package\]/,/^\[/ s/^version = .*/version = \"$version\"/" Cargo.toml && rm Cargo.toml.bak
    sed -i.bak -e "s/^version: .*/version: $version/" -e "s/^appVersion: .*/appVersion: \"$version\"/" "$chart"
    rm "$chart.bak"
    cargo update --workspace --offline
    just gen
    cp target/configuration.json docs/configuration-released.json
    cp docs/openapi.json docs/openapi-released.json # what the next version may not take away: nothing_was_taken_away
    sed -i.bak -E "s/(moot-|\/v|^MOOT_VERSION=|^What works in version )[0-9]+\.[0-9]+\.[0-9]+/\1$version/g" README.md && rm README.md.bak # what it says to download
    UPDATE_DB=1 cargo test --quiet -p moot-server --test it old_databases_open
    cargo test --quiet --workspace --locked # a test may read the version, and step 2 had the old one
    sed -i.bak "s/^## Unreleased\$/## Unreleased\\
\\
## $version ($(date +%F))/" CHANGELOG.md && rm CHANGELOG.md.bak
  fi

  # ---- 5. Commit and push
  grep -qxF "version: $version" "$chart" && grep -qxF "appVersion: \"$version\"" "$chart" || stop "$chart must match $version"
  step "pushing the commit"
  # A retry changes the panel timestamp. That alone must not replace the tested commit.
  if ! clean; then
    git add -A
    git commit --quiet -m "Release $version"
  fi
  trap - EXIT
  git push --quiet --no-follow-tags origin main

  # ---- 6. Wait for CI: the tag comes after it, because it can never move
  step "waiting for CI"
  wait_for ci.yml "$(git rev-parse HEAD)" || stop "ci.yml did not pass on this commit"
  step "waiting for everything that a push does not run"
  full "$(git rev-parse HEAD)" || stop "full.yml did not pass on this commit"

  # ---- 7. The hosted check must identify this exact candidate, not an earlier build.
  candidate="$(git rev-parse HEAD)"
  evidence="target/cloudflare/candidate-$tag"
  [ -s "$evidence" ] && [ "$(<"$evidence")" = "hosted $candidate" ] ||
    stop "verify the hosted candidate $candidate and record it in $evidence (release.md, Cloudflare distribution)"
  step "pushing the tag"
  if git show-ref --verify --quiet "refs/tags/$tag"; then
    [ "$(git cat-file -t "refs/tags/$tag")" = tag ] && [ "$(git rev-parse "refs/tags/$tag^{commit}")" = "$candidate" ] ||
      stop "local tag $tag is not an annotated tag on the candidate"
  else
    git tag --annotate "$tag" -m "moot $version"
  fi
  git push --quiet --no-follow-tags origin "refs/tags/$tag"
fi
git fetch --quiet --tags origin
commit="$(git rev-parse "refs/tags/$tag^{commit}")"

# ---- 8. Wait for the image, chart and GitHub release
step "waiting for the image, the chart, the programs, the Worker and the GitHub release"
wait_for release.yml "$commit" || stop "release.yml did not pass on $tag"

# ---- 9. Update the tap
step "updating the tap"
clone=target/homebrew-tap
rm -rf "$clone"
git clone --quiet --depth 1 "$tap" "$clone"
sed -i.bak -E "s/^( +tag: +)\"[^\"]*\"/\1\"$tag\"/; s/^( +revision: +)\"[^\"]*\"/\1\"$commit\"/" "$clone/Formula/moot.rb"
rm "$clone/Formula/moot.rb.bak"
if ! git -C "$clone" diff --quiet; then
  git -C "$clone" --no-pager diff --stat
  git -C "$clone" commit --quiet -am "Update moot to $version"
  git -C "$clone" push --quiet --no-follow-tags origin main
fi

# ---- 10. Upgrade this Mac. The old server keeps running meanwhile
step "upgrading this Mac"
grep -qx helico-tech/tap <<< "$(brew tap)" || brew tap helico-tech/tap "$tap"
brew update
if brew list --versions moot > /dev/null 2>&1; then brew upgrade "$formula"; else brew install "$formula"; fi
brew test "$formula"

# ---- 11. Restart
step "restarting the server"
running() { curl -fsS -H 'content-type: application/json' -d '{}' "$server/api/v1/server.info" | jq -r .version; }
# `run`, not `start` or `restart`: the owner does not want moot to start when they sign in to the Mac.
[ "$(running 2> /dev/null)" = "$version" ] || { brew services stop moot; brew services run moot; }

# ---- 12. Smoke check
step "smoke check"
curl -fsS --retry 30 --retry-delay 1 --retry-connrefused "$server/healthz" > /dev/null || stop "nothing answers on $server"
[ "$(running)" = "$version" ] || stop "the server on $server is not $version"
[ "$(moot --version)" = "moot $version" ] || stop "moot --version does not say $version: $(command -v moot)"
anyone_can_pull() {
  local token
  token="$(curl -fsS "https://ghcr.io/token?scope=repository:helico-tech/$1:pull" | jq -er .token)" &&
    curl -fsS -o /dev/null -H "Authorization: Bearer $token" -H "Accept: application/vnd.oci.image.$2.v1+json" \
      "https://ghcr.io/v2/helico-tech/$1/manifests/$version"
}
if ! anyone_can_pull moot index; then
  private="nobody else can pull the image: make the package public at https://github.com/orgs/helico-tech/packages/container/moot/settings"
  [ "$version" = 0.1.0 ] || stop "$private"
  echo "release: $private" >&2 # expected this once: GitHub makes a new package private, and only the owner can change that
fi

if ! anyone_can_pull charts/moot manifest; then
  private="cannot pull the chart anonymously: make the charts/moot package public at https://github.com/orgs/helico-tech/packages/container/charts%2Fmoot/settings"
  [ "$version" = 0.9.0 ] || stop "$private"
  echo "release: $private" >&2 # the first chart is private too
fi

# ---- 13. Deploy the site
step "deploying the site"
(
  # A resumed release may have more commits on main. Publish only the tagged files.
  snapshot="$(mktemp -d)"
  trap 'rm -rf "$snapshot"' EXIT
  repo="$(git rev-parse --absolute-git-dir)"
  git archive "$commit" site Cargo.toml docs/openapi.json docs/openapi-released.json docs/api-examples.json | tar -xf - -C "$snapshot"
  cd "$snapshot"
  GIT_DIR="$repo" node site/build.mjs
  npx --yes wrangler@4.177.0 deploy --config site/wrangler.jsonc
)
curl -fsS --retry 5 --retry-all-errors -o /dev/null https://moot.helico.app/

# ---- 14. Record only what the released button actually installed.
step "checking the published Worker"
[ -s "target/cloudflare/verified-$tag" ] || stop "check the released button and server.info (release.md, Cloudflare distribution)"
(
  downloads="$(mktemp -d)"
  trap 'rm -rf "$downloads"' EXIT
  gh release download "$tag" --repo helico-tech/moot --dir "$downloads" --pattern SHA256SUMS --pattern "moot-$version-cloudflare.tar.gz"
  tree="$(gh api repos/helico-tech/moot-cloudflare/commits/main --jq .commit.tree.sha)"
  node scripts/distribute-cloudflare.mjs released "$downloads" "$tag" "$tree"
)
step "recording it"
node scripts/progress.mjs release "$milestone" "$tag" brew
node scripts/progress.mjs now ""
git commit --quiet -m "Record the release of $version [skip ci]" -- work/progress.json
git push --quiet --no-follow-tags origin main
printf '\nmoot %s is out.\n' "$version"
