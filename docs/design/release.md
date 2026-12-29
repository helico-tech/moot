# Release

How moot is built, released, installed and shown to the world. It expands
[architecture.md](../architecture.md). Tests and gates are in [testing.md](testing.md), the look in
[ui.md](ui.md). Files shown whole on this page go into the repository as they are.

1 [Versions](#1-versions) · 2 [Repository](#2-the-repository) · 3 [justfile](#3-the-justfile) ·
4 [CI](#4-ci) · 5 [Homebrew](#5-homebrew) · 6 [Releasing](#6-releasing) · 7 [Docker](#7-docker) ·
8 [Running it](#8-running-it-for-real) · 9 [Product site](#9-the-product-site) · 10 [README](#10-the-readme) ·
[Not in v1](#not-in-v1)

## 1. Versions

| Milestone | M0 | M1 | M2 | M2.5 | M3 | M4 | M5 | M5.3 | M5.5 | M6 |
|---|---|---|---|---|---|---|---|---|---|---|
| Version | 0.1.0 | 0.2.0 | 0.3.0 | 0.4.0 | 0.5.0 | 0.6.0 | 0.7.0 | 0.8.0 | 0.9.0 | 1.0.0 |

- Every milestone ends with a release. A fix in between raises the last number: 0.2.1. After 1.0.0 a
  release with something new raises the middle number.
- The milestone follows from the version, by this table: the release script finds it in `work/progress.json` by the first two
  numbers.
- A release is always cut from `main`. There are no release branches and no pre-releases, so what is
  on `main` must always be fit to release.

**One place.** The version is `[workspace.package] version` in `Cargo.toml`. Every crate has
`version.workspace = true` (also `edition`, `license` and `repository`). `moot --version`,
`server.info` and the OpenAPI document read `CARGO_PKG_VERSION`. The web app's `package.json` stays
at `"version": "0.0.0"` and `"private": true`: it is never published.

**Tags** are annotated: `v0.2.0`, on the release commit on `main`. A pushed tag never moves and is
never deleted, because the Homebrew formula names its commit.

**CHANGELOG.md** is written for people who use or host moot. A story that they would notice adds its
line under `Unreleased` in the same commit. The release script turns that heading into the version.

```markdown
# Changelog

What changed for people who use or host moot. Newest first.

## Unreleased

## 0.2.0 (2026-12-30)

- Channels: make public and private ones, browse them, join and leave.
- Fixed: signing out in one tab now signs out the others.
- **When you upgrade:** the first start takes about a minute on a large database.
```

One flat list per version: new things first, then lines that start with `Fixed:`, then
`**When you upgrade:**` lines for anything the host must know or do. The heading must be
`## <version> (<date>)`: the release job finds the notes by it.

## 2. The repository

`github.com/helico-tech/moot`, public, branch `main`, licence MIT OR Apache-2.0 (`LICENSE-MIT`,
`LICENSE-APACHE`, copyright "The moot contributors").

**The first push** is the finished design, before any code:

| In it | Not in it |
|---|---|
| `README.md` (short: what moot will be, "Nothing to install yet"), `AGENTS.md`, `CLAUDE.md`, both licences, `.gitignore`, `docs/`, `work/`, `scripts/progress.mjs` | `.github/workflows/`: it comes with the first commit that has a Cargo workspace, so `main` is never red for lack of code |

Before the first commit, `.gitignore` gets `/.claude/` in place of `.claude/worktrees/`, and `/deploy/compose/.env`; and
it loses `/site/dist`, which nothing makes.

Before the push, check what becomes public. History cannot be taken back.

```sh
git grep -nIE '/[U]sers/|/[V]olumes/|gh[op]_[A-Za-z0-9]{20}|PRIVATE [K]EY'   # prints nothing; [U] keeps it from finding this line
git log --format='%an <%ae>' | sort -u                             # a name and address the owner accepts in public
```

Also search every file, this page too, for the names of the owner's private repositories, typed by hand, and for
links to them. The Homebrew tap is the one that may be named: section 5 cannot do without it. Then:

```sh
gh repo create helico-tech/moot --public --source . --remote origin \
  --description "Team chat that a small team hosts for itself" --homepage https://moot.helico.app
git push -u origin main
gh repo edit --enable-wiki=false --enable-projects=false --add-topic chat --add-topic self-hosted --add-topic rust --add-topic mcp
gh api -X PUT repos/helico-tech/moot/private-vulnerability-reporting
gh api -X POST repos/helico-tech/moot/rulesets --input - <<'JSON'
{"name": "main", "target": "branch", "enforcement": "active",
 "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
 "rules": [{"type": "deletion"}, {"type": "non_fast_forward"}]}
JSON
gh api -X POST repos/helico-tech/moot/rulesets --input - <<'JSON'
{"name": "release tags", "target": "tag", "enforcement": "active",
 "conditions": {"ref_name": {"include": ["refs/tags/v*"], "exclude": []}},
 "rules": [{"type": "deletion"}, {"type": "update"}]}
JSON
```

The builder pushes to `main`. Other people send pull requests. CI has no secrets of its own, so it is
safe for pull requests from forks. Never use `pull_request_target`.

## 3. The justfile

CI runs the same recipes as people do, so a check exists once. Each recipe, and each job of section 4, comes with the
story that makes what it runs.

```just
# moot. `just` alone lists the recipes.

ui := "crates/moot-web/ui"
site_shots := "conversation--thread-open--desktop conversation--long--phone search--results--desktop"

[private]
default:
    @just --list --unsorted

# The server on :8585 with demo data and Vite on :5173, both reloading
dev: _npm
    node scripts/dev.mjs

# What must pass before a commit; the browser tests are `just e2e`
ci: rust web

# Format, clippy and all Rust tests; the contract checks are among the tests
rust:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked

# Generated types are current, tsc, the UI build, Vitest
web: _npm
    cd {{ui}} && ! grep -rn waitForTimeout e2e/
    cd {{ui}} && npm run gen -- --check
    cd {{ui}} && npm run build
    cd {{ui}} && npm test

# Playwright against the real binary; arguments go to Playwright
e2e *args: _binary _browser
    cd {{ui}} && npm run e2e -- {{args}}

# Every screen into target/shots/, with the UX scan; `just shots search` takes the ids with "search"
shots filter="" *args: _no-ui _binary _browser
    cd {{ui}} && npm run shots -- --grep {{quote(filter)}} {{args}}

# The speed budgets, on a release binary
speed: _npm _browser
    cd {{ui}} && npm run build
    cargo build --release --locked -p moot
    MOOT_BIN={{quote(justfile_directory() / "target/release/moot")}} node scripts/speed.mjs

# Rewrite docs/openapi.json, docs/api-examples.json, the block in docs/design/settings.md and schema.gen.ts
gen: _npm
    UPDATE_OPENAPI=1 cargo test --quiet -p moot-server --test it openapi_is_current
    UPDATE_SETTINGS=1 cargo test --quiet -p moot-server --lib the_page_is_current
    UPDATE_EXAMPLES=1 cargo test --quiet -p moot --bin moot every_example_works
    cd {{ui}} && npm run gen

# The product site: take its pictures (desktop at 2x), copy them, then photograph and scan the site itself
site: _binary _browser
    cd {{ui}} && SHOT_SCALE=2 npm run shots -- --grep "conversation/thread-open|conversation/long|search/results"
    for shot in {{site_shots}}; do cp target/shots/$shot-light.png target/shots/$shot-dark.png site/public/shots/; done
    cd {{ui}} && npm run site

# The program to download, for the kind of machine this runs on, into target/programs/
program: _npm
    cd {{ui}} && npm run build
    scripts/program.sh

# Release a version from main, for example `just release 0.2.0`
release version:
    scripts/release.sh {{version}}

# npm ci, only when the lockfile is newer than what is installed
_npm:
    cd {{ui}} && { [ node_modules/.package-lock.json -nt package-lock.json ] || npm ci; }

# The debug binary with the current UI inside
_binary: _npm
    cd {{ui}} && npm run build
    cargo build --locked -p moot

# The same without the web app, for the screen no-ui/page. Before `_binary`, which puts the whole one back in its place
_no-ui:
    cargo build --locked -p moot --features moot-web/no-ui
    ln -f target/debug/moot target/debug/moot-no-ui

_browser: _npm
    cd {{ui}} && npx playwright install chromium {{ if os() == "macos" { "" } else { "webkit" } }}
```

`_` recipes are helpers that the list hides. `just` runs every recipe from the repository root. Quote paths: the
folder it sits in may have a space in its name. testing.md says what `e2e`, `shots` and `speed` check.

**The scripts in `crates/moot-web/ui/package.json`:**

| Script | Runs |
|---|---|
| `dev` | `vite` |
| `gen` | `npx --yes openapi-typescript@7.13.0 ../../../docs/openapi.json --default-non-nullable=false -o src/api/schema.gen.ts`. It cannot be a dependency: it wants an older TypeScript. With `--check` it writes nothing and exits 1 when the file is stale |
| `build` | `tsc --noEmit && vite build && node scripts/gzip.mjs`. The last one writes `app.js.gz` beside each `.js` and `.css` in `dist`; `build.rs` embeds only the packed one |
| `test` | `vitest run` |
| `e2e` | `playwright test --project=chromium --project=webkit` |
| `shots`, `speed`, `site` | `playwright test --project=shots`, `--project=speed`, `--project=site`. `SHOT_SCALE=2` takes desktop pictures at 2× instead of 1× |

`MOOT_BIN` names the binary that Playwright starts. Default: `target/debug/moot`.
`crates/moot-web/ui/.npmrc` holds one line, `ignore-scripts=true`: no package runs code while it
installs. Homebrew installs that way too, so the UI must build without install scripts.

**`scripts/dev.mjs`** needs only Node:

- It starts `cargo run -p moot -- serve --demo` and `npm run dev`, and prefixes each line with
  `server` or `web`.
- It watches `Cargo.toml` and `crates/**/*.{rs,toml,sql}` with `fs.watch(…, { recursive: true })`,
  leaving out `ui/` and `target/`. 200 ms after the last change it runs `cargo build -p moot`. When
  that works it stops the server and starts the new one. When it fails the old server keeps running.
- Ctrl-C stops both. If one exits, the other is stopped too.
- It sets `MOOT_URL` to `http://localhost:5173` when it is not set: that is the address the browser sees, and the only
  other one at which moot signs anybody in is its own port.
- It sets `MOOT_ADDR` to `127.0.0.1:8585` when it is not set, so it never meets an installed moot on 8484. When the
  port is taken it says so, names `MOOT_ADDR=127.0.0.1:8686 just dev`, and stops.

Vite proxies `^/([a-z][a-z0-9-]*/)?api/v1/` (with `ws: true`), `^/[a-z][a-z0-9-]*/(files/|hooks/|mcp$)` and `/healthz`, to
`http://${process.env.MOOT_ADDR ?? "127.0.0.1:8585"}`. It leaves `Host` alone (`changeOrigin: false`), so the server's same-origin check passes on :5173.

**Toolchains.** Keep these three on the same Rust release. Homebrew builds with its own newest Rust.

| Where | Rust | Node |
|---|---|---|
| `rust-toolchain.toml` (people, CI) | `channel = "1.100.1"`, `components = ["rustfmt", "clippy"]` | |
| `deploy/docker/Dockerfile` | `RUST_VERSION=1.100.1` | 24 |
| `Cargo.toml` | `rust-version = "1.100"` | |
| `.github/workflows/` | from `rust-toolchain.toml` | 24, the oldest that is supported |

`Cargo.toml` sets `[profile.release]` to `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`.

## 4. CI

| Workflow | Runs on | Does |
|---|---|---|
| `ci.yml` | pull requests, `main`, and a branch `try/**`: what is not on `main` yet, tried in Safari | tests; publishes nothing |
| `release.yml` | a tag `v*` | the image, the programs to download, the GitHub release |

A tag does not repeat the tests. `release.yml` refuses a commit whose `ci` run on `main` did not pass.
Everything runs on Linux, but for the program for the Mac, which is built on one.
The release script runs `just ci` and the browser tests on the owner's Mac, and there also
`just speed`: the speed budgets are not measured on shared machines. Only a job that fails uploads its pictures and
traces, for three days, because the free storage for them is small. The builder pushes once per story, not per commit.

`.github/workflows/ci.yml`:

```yaml
name: ci

on:
  push:
    branches: [main, "try/**"]
  pull_request:

permissions:
  contents: read

concurrency:
  group: ci-${{ github.ref }}
  # Never on main: scripts/release.sh waits for the run of its own commit.
  cancel-in-progress: ${{ github.event_name == 'pull_request' }}

env:
  CARGO_TERM_COLOR: always
  CARGO_INCREMENTAL: "0"
  CARGO_PROFILE_DEV_DEBUG: line-tables-only

jobs:
  rust:
    runs-on: ubuntu-latest
    timeout-minutes: 30   # a test that hangs must not run for GitHub's own 6 hours
    steps:
      - uses: actions/checkout@v7
      - run: rustup toolchain install   # the one in rust-toolchain.toml
      - uses: Swatinem/rust-cache@v2
      - uses: extractions/setup-just@v4
      - run: just rust
      - run: sudo deploy/systemd/smoke.sh target/debug/moot   # the one that the tests ran

  web:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: extractions/setup-just@v4
      - uses: actions/setup-node@v7
        with:
          node-version: 24
          cache: npm
          cache-dependency-path: crates/moot-web/ui/package-lock.json
      - run: just web

  e2e:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: rustup toolchain install
      - uses: Swatinem/rust-cache@v2
      - uses: extractions/setup-just@v4
      - uses: actions/setup-node@v7
        with:
          node-version: 24
          cache: npm
          cache-dependency-path: crates/moot-web/ui/package-lock.json
      - run: npm ci
        working-directory: crates/moot-web/ui
      - run: npx playwright install --with-deps chromium webkit
        working-directory: crates/moot-web/ui
      - run: just e2e
      - uses: actions/upload-artifact@v7
        if: failure()
        with:
          name: traces
          path: crates/moot-web/ui/test-results
          retention-days: 3
          if-no-files-found: ignore

  shots:
    strategy:
      fail-fast: false
      matrix:
        part: [1, 2, 3, 4]
    runs-on: ubuntu-latest
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v7
      - run: rustup toolchain install
      - uses: Swatinem/rust-cache@v2
      - uses: extractions/setup-just@v4
      - uses: actions/setup-node@v7
        with:
          node-version: 24
          cache: npm
          cache-dependency-path: crates/moot-web/ui/package-lock.json
      - run: npm ci
        working-directory: crates/moot-web/ui
      - run: npx playwright install --with-deps chromium webkit
        working-directory: crates/moot-web/ui
      - run: just shots "" --shard=${{ matrix.part }}/4
      - uses: actions/upload-artifact@v7
        if: failure()
        with:
          name: shots-${{ matrix.part }}
          path: |
            target/shots
            crates/moot-web/ui/test-results
          retention-days: 3
          if-no-files-found: ignore

  docker:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: docker/setup-buildx-action@v4
      - uses: docker/build-push-action@v7
        with:
          context: .
          file: deploy/docker/Dockerfile
          load: true
          tags: moot:ci
          cache-from: type=gha
          cache-to: type=gha,mode=max
      - run: deploy/docker/smoke.sh moot:ci
      - run: MOOT_HOST=chat.example.com docker compose -f deploy/compose/docker-compose.yml config --quiet   # from M5.5

  # The program to download, when what can break only there has changed: a library, which has to build with musl too, or how
  # it is made. A release changes Cargo.lock as well, so it is tried before each tag.
  program:
    runs-on: ubuntu-latest
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - id: changed
        env:
          BEFORE: ${{ github.event.pull_request.base.sha || github.event.before }}
        run: |   # without a commit to compare with, git fails, and it is built
          git diff --quiet "$BEFORE" HEAD -- Cargo.lock .github/workflows scripts/program.sh deploy/systemd ||
            echo yes=true >> "$GITHUB_OUTPUT"
      - if: steps.changed.outputs.yes
        run: rustup toolchain install
      - if: steps.changed.outputs.yes
        uses: extractions/setup-just@v4
      - if: steps.changed.outputs.yes
        uses: actions/setup-node@v7
        with:
          node-version: 24
          cache: npm
          cache-dependency-path: crates/moot-web/ui/package-lock.json
      - if: steps.changed.outputs.yes
        run: sudo apt-get update && sudo apt-get install --yes musl-tools
      - if: steps.changed.outputs.yes
        run: just program
```

`.github/workflows/release.yml`:

```yaml
# Runs when scripts/release.sh pushes a version tag. Nothing else publishes.
name: release

on:
  push:
    tags: ["v*"]

permissions:
  contents: read

env:
  IMAGE: ghcr.io/${{ github.repository }}

jobs:
  check:
    permissions:
      actions: read
      contents: read
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - name: The tag matches Cargo.toml
        run: |
          version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
          if [ "$GITHUB_REF_NAME" != "v$version" ]; then
            echo "::error::tag $GITHUB_REF_NAME, but Cargo.toml says $version"
            exit 1
          fi
      - name: This commit passed ci on main
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          result="$(gh run list --workflow ci.yml --branch main --commit "$GITHUB_SHA" --json conclusion --jq '.[0].conclusion')"
          if [ "$result" != success ]; then
            echo "::error::ci on $GITHUB_SHA: ${result:-no run}"
            exit 1
          fi

  # Each architecture builds on its own machine and pushes by digest, so no version tag
  # exists until both have passed their tests.
  image:
    needs: check
    permissions:
      contents: read
      packages: write
    strategy:
      matrix:
        include:
          - platform: linux/amd64
            runner: ubuntu-latest
          - platform: linux/arm64
            runner: ubuntu-24.04-arm
    runs-on: ${{ matrix.runner }}
    steps:
      - uses: actions/checkout@v7
      - uses: docker/setup-buildx-action@v4
      - uses: docker/login-action@v4
        with:
          registry: ghcr.io
          username: ${{ github.actor }}
          password: ${{ secrets.GITHUB_TOKEN }}
      - id: build
        uses: docker/build-push-action@v7
        with:
          context: .
          file: deploy/docker/Dockerfile
          platforms: ${{ matrix.platform }}
          labels: |
            org.opencontainers.image.source=${{ github.server_url }}/${{ github.repository }}
            org.opencontainers.image.version=${{ github.ref_name }}
            org.opencontainers.image.revision=${{ github.sha }}
            org.opencontainers.image.licenses=MIT OR Apache-2.0
          outputs: type=image,name=${{ env.IMAGE }},push-by-digest=true,name-canonical=true,push=true
          cache-from: type=gha,scope=${{ matrix.platform }}
          cache-to: type=gha,mode=max,scope=${{ matrix.platform }}
      - name: Smoke test the pushed image
        run: deploy/docker/smoke.sh "$IMAGE@$DIGEST"
        env:
          DIGEST: ${{ steps.build.outputs.digest }}
      - name: Keep the digest
        env:
          DIGEST: ${{ steps.build.outputs.digest }}
        run: |
          mkdir -p "$RUNNER_TEMP/digests"
          touch "$RUNNER_TEMP/digests/${DIGEST#sha256:}"
      - uses: actions/upload-artifact@v7
        with:
          name: digest-${{ strategy.job-index }}
          path: ${{ runner.temp }}/digests/*
          if-no-files-found: error

  # The programs to download. Each is built, packed and started on its own kind of machine.
  program:
    needs: check
    strategy:
      matrix:
        runner: [ubuntu-latest, ubuntu-24.04-arm, macos-latest]
    runs-on: ${{ matrix.runner }}
    timeout-minutes: 45
    steps:
      - uses: actions/checkout@v7
      - run: rustup toolchain install   # the one in rust-toolchain.toml
      - uses: extractions/setup-just@v4
      - uses: actions/setup-node@v7
        with:
          node-version: 24
          cache: npm
          cache-dependency-path: crates/moot-web/ui/package-lock.json
      - if: runner.os == 'Linux'
        run: sudo apt-get update && sudo apt-get install --yes musl-tools
      - run: just program
      - uses: actions/upload-artifact@v7
        with:
          name: program-${{ strategy.job-index }}
          path: target/programs/*.tar.gz
          retention-days: 3
          if-no-files-found: error

  manifest:
    needs: [image, program]   # no version of the image without the programs
    permissions:
      contents: read
      packages: write
    runs-on: ubuntu-latest
    steps:
      - uses: actions/download-artifact@v8
        with:
          pattern: digest-*
          path: ${{ runner.temp }}/digests
          merge-multiple: true
      - uses: docker/setup-buildx-action@v4
      - uses: docker/login-action@v4
        with:
          registry: ghcr.io
          username: ${{ github.actor }}
          password: ${{ secrets.GITHUB_TOKEN }}
      - uses: docker/metadata-action@v6
        with:
          images: ${{ env.IMAGE }}
          tags: |
            type=semver,pattern={{version}}
            type=semver,pattern={{major}}.{{minor}}
      - name: Create the tags for both architectures
        working-directory: ${{ runner.temp }}/digests
        run: |
          tags=()
          while read -r tag; do tags+=(-t "$tag"); done < <(jq -r '.tags[]' <<< "$DOCKER_METADATA_OUTPUT_JSON")
          refs=()
          for digest in *; do refs+=("$IMAGE@sha256:$digest"); done
          docker buildx imagetools create "${tags[@]}" "${refs[@]}"
      - run: docker buildx imagetools inspect "$IMAGE:$DOCKER_METADATA_OUTPUT_VERSION"

  notes:
    needs: manifest
    permissions:
      contents: write
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: actions/download-artifact@v8
        with:
          pattern: program-*
          path: programs
          merge-multiple: true
      - name: Make the GitHub release from CHANGELOG.md, with the programs
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          version="${GITHUB_REF_NAME#v}"
          awk -v v="$version" '/^## /{on = ($2 == v); next} on' CHANGELOG.md > notes.md
          grep -q '[^[:space:]]' notes.md || { echo "::error::no section $version in CHANGELOG.md"; exit 1; }
          cd programs   # sha256sum fails when one of the three is missing, and then there is no release
          sha256sum "moot-$version-"{x86_64-linux,aarch64-linux,aarch64-macos}.tar.gz > SHA256SUMS
          gh release create "$GITHUB_REF_NAME" --verify-tag --title "moot $version" --notes-file ../notes.md SHA256SUMS ./*.tar.gz
```

**Once, by hand, after 0.1.0:** GitHub makes a new package private, also for a public repository. The
owner opens the package `moot` in the organization's Packages, then Package settings, Change
visibility, Public. This cannot be undone. Until then nobody else can pull the image.

## 5. Homebrew

The formula lives in the tap `helico-tech/homebrew-tap`, and only there. It builds from source, pinned
to a tag and the full commit hash, like the tap's other formula.

`Formula/moot.rb`:

```ruby
class Moot < Formula
  desc "Team chat that a small team hosts for itself"
  homepage "https://moot.helico.app"
  url "https://github.com/helico-tech/moot.git",
      tag:      "v0.1.0",
      revision: "0123456789abcdef0123456789abcdef01234567"
  license any_of: ["MIT", "Apache-2.0"]
  head "https://github.com/helico-tech/moot.git", branch: "main"

  depends_on "node" => :build
  depends_on "rust" => :build

  # The only step with network access: `install` runs offline.
  def fetch
    system "cargo", "fetch", *std_cargo_fetch_args
    cd "crates/moot-web/ui" do
      system "npm", "ci", *std_npm_args(prefix: false)
    end
  end

  def install
    # First the web app: moot-web compiles ui/dist into the binary.
    cd "crates/moot-web/ui" do
      system "npm", "run", "build"
    end
    system "cargo", "install", *std_cargo_args(path: "crates/moot")
  end

  service do
    run [opt_bin/"moot", "serve"]
    keep_alive true
    environment_variables MOOT_LOG_FILE: "#{var}/log/moot/moot.log"
    log_path var/"log/moot.out.log"
    error_log_path var/"log/moot.out.log"
  end

  test do
    assert_equal "moot #{version}", shell_output("#{bin}/moot --version").strip

    port = free_port
    pid = spawn bin/"moot", "serve", "--addr", "127.0.0.1:#{port}", "--data", testpath/"data"
    begin
      system "curl", "--fail", "--silent", "--show-error", "--retry", "20", "--retry-delay", "1",
             "--retry-connrefused", "http://127.0.0.1:#{port}/healthz"
      page = shell_output("curl --fail --silent http://localhost:#{port}/")
      assert_match "<div id=\"root\">", page
      refute_empty testpath.glob("data/*.db")
    ensure
      Process.kill "TERM", pid
      Process.wait pid
    end
  end
end
```

How it works:

- Homebrew runs `fetch` with network access and `install` without, both without access to the home
  folder. So both lockfiles are committed, no `build.rs` downloads anything, and nothing is read from
  outside the source tree. `std_cargo_args` adds `--locked` and `--offline`.
- Rust and Node are needed to build only. `brew autoremove` may remove them afterwards.
- `brew services run moot` runs moot now, not at each sign-in to the Mac. launchd starts it again if it stops. It listens
  on `127.0.0.1:8484`. It keeps its data where `moot serve` by hand does, `~/Library/Application Support/moot`, so
  `moot setup-link` and `moot sign-in-link` find it without `--data`.
- The service sets `MOOT_LOG_FILE`. It beats `log_file` in `config.toml`, and moot says so at the start. launchd catches stdout and stderr in `moot.out.log`, including the reason a start failed.
- The last two lines of the test fit 0.3.0 and 0.4.0: a page at `127.0.0.1` goes to `localhost` from 0.4.0 on, and `moot.db` is
  then no longer at the top. So the tap gets them before the release of 0.4.0 (M2.5-08), as a commit of its own, and the release
  script goes on changing two lines only.
- For 0.1.0, put the real commit in `revision`: `git rev-parse 'v0.1.0^{commit}'`. From then on
  the release script changes `tag` and `revision` and nothing else.

**What the formula, the image and the release script need from `moot`:**

| Behaviour | Exactly |
|---|---|
| `moot --version` | prints `moot 0.2.0` |
| `moot serve` | makes the data folder when it is missing, with mode 0700, and its files with 0600. One server per folder: it holds a lock on `moot.lock` ([contract.md](contract.md#2-tables)) |
| stdout of `serve` | `Listening on http://localhost:8484` (whichever loopback address it is), flushed at once, because stdout is a file here. In a terminal also `Set up moot: http://…/setup#<token>` before setup: anywhere else that would be a link in a log. With `log_format = "json"` stdout stays empty where nobody looks |
| The file | without `--config`, `--data` and `MOOT_CONFIG`: `~/.config/moot/config.toml`, else `/etc/moot/config.toml` ([settings.md](settings.md#3-the-order)). What the image and the unit set beats it |
| A wrong setting | `serve` ends with exit code 2 before it opens anything, and says all that is wrong |
| `setup-link` | the link starts with `url`; without it with `http://localhost:` and the port |
| [The log](log.md) of `serve` | stderr unless a file is set. In a terminal with a file, both. Its first line names the file with the settings and the data folder. It says so when others will need HTTPS, when the passkeys are of another host name than `url`, when something [looks wrong with the settings](settings.md#4-moot-config), and when it moved a folder from before 0.4.0 aside ([contract.md](contract.md#where-passkeys-work)) |
| `GET /healthz` | 200 and `ok`, only after every database is open and migrated |
| `GET /healthz/full` | 200 and `ok`, or 503 and `not well` if the disk is full or a database cannot be written. Use for alerts, never to restart moot: people can still read. |
| SIGTERM | no new requests, close the event streams with 1001 `restarting`, finish the write that is running, exit 0 within 10 seconds |
| `setup-link`, `sign-in-link <handle>` | use the same settings as `serve` (`--config`, `--data`, `--url`, `--addr`, their variables and defaults) and run beside it. They print the link and nothing else. With SQLite and no `server.db` in that folder they name the folder, say "Is the server using another one? Pass --data", and exit 4 |

### What the owner types

Install and start, the first time. The tap is private, so git must be signed in to GitHub: over https, through
`gh auth setup-git`.

```sh
brew tap helico-tech/tap https://github.com/helico-tech/homebrew-tap.git
brew install helico-tech/tap/moot
brew services run moot
curl -fsS --retry 30 --retry-delay 1 --retry-connrefused --retry-max-time 30 --max-time 2 http://127.0.0.1:8484/healthz -o /dev/null && moot setup-link
```

Open the link it prints. If the check times out, see `tail "$(brew --prefix)/var/log/moot.out.log"`.

Write the formula's full name in `brew install` and `brew upgrade`. Homebrew loads a formula from
someone's own tap only when it is trusted, and the full name trusts this one formula.

Upgrade, at any milestone:

```sh
brew update
brew upgrade helico-tech/tap/moot
brew services stop moot && brew services run moot
```

| To | Type |
|---|---|
| See if it runs | `brew services info moot` |
| Read the log | `tail -F "$(brew --prefix)/var/log/moot/moot.log"` |
| When moot does not start, look here | `tail "$(brew --prefix)/var/log/moot.out.log"`. launchd tries again every 10 seconds, so the reason is there many times |
| See the settings | `moot config` |
| Stop it | `brew services stop moot` |
| Look at the demo | `moot serve --demo --addr 127.0.0.1:8585` |
| Test the install | `brew test helico-tech/tap/moot` |
| Build what is on `main` | `brew uninstall moot && brew install --HEAD helico-tech/tap/moot` |

The settings are in `~/.config/moot/config.toml` ([where the file is](settings.md#3-the-order), [all of them](settings.md#2-the-table)). The service
and the commands in a terminal both read it, so `moot setup-link` and `moot sign-in-link` make links to the right address by themselves:

```toml
url = "https://chat.example.com"
```

After a change, a line that leaves alone what runs when something in the file is wrong:

```sh
moot config --config ~/.config/moot/config.toml > /dev/null && brew services stop moot && brew services run moot
```

After another `url` everybody needs a passkey for the new name: `moot sign-in-link <your handle>` first ([below](#when-the-address-changes)).

The other way are variables, in `~/.homebrew/services/moot.env` (in `$XDG_CONFIG_HOME/homebrew/services/moot.env` when that variable is
set), one `NAME=value` a line, such as `MOOT_URL=https://chat.example.com`. That file must not be writable by others. Whoever has one can keep it. A variable beats
the line in `config.toml`, and moot says so at the start. Only the service reads that file, so with it a command in a
terminal needs `--url`: else the link, and the passkey made there, are for `localhost`.

### Updating the tap

**Before releasing 0.8.0**, put the `service do` block above in the tap's `Formula/moot.rb` in a separate commit. Step 9 of the
release changes only `tag` and `revision`. By hand it is the same:

```sh
rm -rf target/homebrew-tap
git clone --quiet --depth 1 https://github.com/helico-tech/homebrew-tap.git target/homebrew-tap
cd target/homebrew-tap
sed -i.bak -E "s/^( +tag: +)\"[^\"]*\"/\1\"v$version\"/; s/^( +revision: +)\"[^\"]*\"/\1\"$commit\"/" Formula/moot.rb
rm Formula/moot.rb.bak
git diff --stat                                       # one file, two lines
git commit -am "Update moot to $version" && git push origin main
```

`$commit` is `git rev-parse "v$version^{commit}"`: the commit, not the tag object. When a release needs
another change to the formula (a build dependency, a path), make it in the tap before that step.

### A private tap, and other people

`brew install helico-tech/tap/moot` works only for people who may read the tap repository. Everyone else
gets "Repository not found". They use the Docker image or build from source, and the README and the site say
so. Do not show them Homebrew commands.

Note, not a decision: making the tap repository public is the one change that opens it. Nothing in the
formula or the release changes, and `brew install helico-tech/tap/moot` then works without `brew tap` and
without a sign-in. Before that, someone must read the tap's other formula and its whole history, because they
become public too.

## 6. Releasing

**Configuration and commands.** Run `just gen` to rebuild [the reference](../configuration.md). The tests read the command tree, the settings table, the chart and Compose file. `just ci` rejects a stale page. It compares existing entries with `docs/configuration-released.json` from 0.9.0 onwards. Review changed or removed inputs before release. Put the exact entry name in backticks and `Migration:` with the steps to take on the same line under Unreleased, for example `Settings: addr`. Only the release script copies the checked contract from `target/configuration.json` to the released snapshot. Release notes link to the page at that tag.

`just release 0.2.0` runs `scripts/release.sh 0.2.0` on the owner's Mac, from a clean `main`, after the
milestone's designer review and security review. It is one bash script with `set -euo pipefail`. Each step
writes `node scripts/progress.mjs now "Releasing 0.2.0: <step>"`, so the panel shows where it is. A check that stops the
script puts the panel's line back: nothing has changed then.

**It can always be run again.** After a failure: fix the cause, run the same command. It skips what is done:

| Steps | Skipped when |
|---|---|
| 1 to 7 | the tag is on `origin` |
| 3 and 4, and in step 1 the look at the version and the changelog | `Cargo.toml` already has the version |
| 9 | the tap's formula already has the tag and its commit |
| 11 | the running server already answers with the version |

Two things are looked at every time, also when the tag is out: the branch is `main`, and no higher version is released. An
old number typed by mistake would otherwise put the tap back. When step 3 or 4 fails, the script puts the files it changed
back, so the next run finds a clean tree.

1. **Check.** Stop with one line at the first thing that is wrong.
   - The version is `X.Y.Z` and higher than the last tag. The branch is `main`, `origin/main` is
     not ahead, and `git status --porcelain -- ':!work/progress.json'` is empty.
   - `CHANGELOG.md` has lines under `Unreleased`.
   - In `work/progress.json`, every story of the milestone is `done`, except the last one, which is the release itself.
     The gates `design` and `security` are `pass`.
   - `gh auth status` works. `git ls-remote https://github.com/helico-tech/homebrew-tap.git` works. The tap has
     `Formula/moot.rb`.
2. **Test.** `just ci`, then gate `ci`. `just e2e`, `just shots` and `just speed`, then gate `e2e`. A failure sets the
   gate to `fail` and stops.
3. **Set the version.**
   ```sh
   sed -i.bak "/^\[workspace.package\]/,/^\[/ s/^version = .*/version = \"$version\"/" Cargo.toml && rm Cargo.toml.bak
   cargo update --workspace --offline          # moot's own crates in Cargo.lock
   just gen                                    # the OpenAPI document and the examples carry the version
   cp docs/openapi.json docs/openapi-released.json   # what the next version may not take away: contract.md, "What stays"
   sed -i.bak -E "s/(moot-|\/v)[0-9]+\.[0-9]+\.[0-9]+/\1$version/g" README.md && rm README.md.bak   # what it says to download
   UPDATE_DB=1 cargo test --quiet -p moot-server --test it old_databases_open   # writes tests/data/v0.4.0/
   cargo test --quiet --workspace --locked     # a test may read the version, and step 2 had the old one
   ```
4. **Close the changelog section.**
   ```sh
   sed -i.bak "s/^## Unreleased\$/## Unreleased\\
   \\
   ## $version ($(date +%F))/" CHANGELOG.md && rm CHANGELOG.md.bak
   ```
5. **Commit and push.** `git add -A`, `git commit -m "Release 0.2.0"` (when there is something to commit),
   `git push origin main`.
6. **Wait for `ci.yml`** on that commit (`wait_for` below). The tag comes after, because it can never move.
7. **Tag.** `git tag -a v0.2.0 -m "moot 0.2.0"`, `git push origin v0.2.0`.
8. **Wait for `release.yml`.** It pushes the image, builds the programs to download, and makes the GitHub release with them
   and `SHA256SUMS`. When one of them is missing there is no release, and no version of the image.
9. **Update the tap** as in section 5.
10. **Upgrade this Mac.** `brew tap` when it is not tapped yet, `brew update`, then `brew upgrade` (the first
    time `brew install`) and `brew test`, each with `helico-tech/tap/moot`. `HOMEBREW_NO_ASK=1` is set: Homebrew else asks
    before it upgrades anything beside moot. The old server keeps running meanwhile.
11. **Restart.** `brew services stop moot` and `brew services run moot`: it runs now, and does not start when the owner signs in
   to the Mac, as `start` and `restart` would arrange. The new version makes its own copy of the
    database before it changes it (section 8, Upgrades).
12. **Smoke check.** All must hold:
    ```sh
    curl -fsS --retry 30 --retry-delay 1 --retry-connrefused http://127.0.0.1:8484/healthz
    curl -fsS -H 'content-type: application/json' -d '{}' http://127.0.0.1:8484/api/v1/server.info | jq -r .version   # 0.2.0
    moot --version                                                                                                    # moot 0.2.0
    token="$(curl -fsS 'https://ghcr.io/token?scope=repository:helico-tech/moot:pull' | jq -r .token)"               # anyone can pull it
    curl -fsS -o /dev/null -H "Authorization: Bearer $token" -H 'Accept: application/vnd.oci.image.index.v1+json' \
      "https://ghcr.io/v2/helico-tech/moot/manifests/$version"
    ```
    For 0.1.0 the last check fails until the owner has made the package public (section 4). The script says so and goes on.
    For any other version it stops.
13. **Deploy the site** when `site/` changed since the last tag (section 9).
14. **Record it.** `node scripts/progress.mjs release M1 v0.2.0 brew`, `node scripts/progress.mjs now ""`, then
    `git commit -m "Record the release of 0.2.0 [skip ci]" -- work/progress.json` and `git push origin main`. Only that
    file is in it, so it needs no CI run.

```sh
wait_for() { # workflow file, commit
  local id=""
  for _ in $(seq 1 30); do
    id="$(gh run list --workflow "$1" --commit "$2" --limit 1 --json databaseId --jq '.[0].databaseId // empty')"
    [ -z "$id" ] || break
    sleep 5
  done
  [ -n "$id" ] || { echo "release: no $1 run for $2" >&2; return 1; }
  gh run watch "$id" --exit-status --interval 20
}
```

**What is recorded.** Only `scripts/progress.mjs` writes `work/progress.json`.

| When | Command | Effect |
|---|---|---|
| each step | `now "Releasing 0.2.0: waiting for CI"` | the panel's line |
| step 2 | `gate M1 ci pass` or `fail`, `gate M1 e2e pass` or `fail` | the gate and a log line |
| step 14 | `release M1 v0.2.0 brew` | the milestone becomes `released`, with its tag and "in Homebrew" |

A fix release (0.2.1) records `release M1 v0.2.1 brew`, so the milestone shows its newest tag.

| It fails at | Then |
|---|---|
| 2, 6 | Nothing is published. Fix, commit, run again. The tag goes on the new commit |
| 8, a fault of GitHub | `gh run rerun <id> --failed`, run again |
| 8, a fault of ours | The tag stays. Fix it and release the next number, 0.2.1 |
| 9 or 10, the formula is wrong | Fix the formula in the tap, run again |
| 10, the source is wrong; 12 | Go back (below) and release the next number |

**Going back** on this Mac: `brew services stop moot`; put the databases' copies back, and take out a workspace that was made after
the upgrade (section 8, Upgrades); `git revert`
the commit in the tap and push it; `brew update`; `brew uninstall moot`; install again; start. Messages written after
the upgrade are lost, so do it at once or fix forward. When the new version brought no migration, the database stays as
it is and nothing is lost.

## 7. Docker

The image is `ghcr.io/helico-tech/moot`, for amd64 and arm64. Tags: `0.2.0`, `0.2` and `latest`. The version
label and the source link are set by the release job.

`deploy/docker/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
#
# The moot image. Build it from the repository root:
#   docker build -f deploy/docker/Dockerfile -t moot .

ARG RUST_VERSION=1.100.1
ARG DEBIAN_RELEASE=trixie

# ---- the web app
FROM node:24-${DEBIAN_RELEASE}-slim AS web
WORKDIR /src/crates/moot-web/ui
COPY crates/moot-web/ui/package.json crates/moot-web/ui/package-lock.json crates/moot-web/ui/.npmrc ./
RUN npm ci
COPY crates/moot-web/ui/ ./
RUN npm run build

# ---- the binary, with the web app inside
FROM rust:${RUST_VERSION}-slim-${DEBIAN_RELEASE} AS build
WORKDIR /src
COPY . .
COPY --from=web /src/crates/moot-web/ui/dist crates/moot-web/ui/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p moot \
 && install -D -m 0755 target/release/moot /out/moot

# ---- what runs
FROM debian:${DEBIAN_RELEASE}-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --system --gid 10001 moot \
 && useradd --system --uid 10001 --gid moot --home-dir /data --shell /usr/sbin/nologin moot \
 && install -d -o moot -g moot -m 0700 /data
COPY --from=build /out/moot /usr/local/bin/moot
ENV MOOT_ADDR=0.0.0.0:8484 MOOT_DATA=/data HOME=/data
WORKDIR /data
VOLUME /data
USER 10001:10001
EXPOSE 8484
# No curl in the image: bash can open a socket itself.
HEALTHCHECK --interval=15s --timeout=5s --start-period=1h --start-interval=1s --retries=3 \
  CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/8484 && printf 'GET /healthz HTTP/1.0\\r\\nHost: localhost\\r\\n\\r\\n' >&3 && head -n1 <&3 | grep -q ' 200 '"]
ENTRYPOINT ["/usr/local/bin/moot"]
CMD ["serve"]
```

`.dockerignore`:

```
# Only the sources go into the build.
.git
.github
.claude
**/.DS_Store
**/node_modules
target
crates/moot-web/ui/dist
crates/moot-web/ui/test-results
crates/moot-web/ui/playwright-report
docs
!docs/openapi.json
site
work
# The image already has its toolchain; this file would make rustup fetch another.
rust-toolchain.toml
```

| Fact | Why |
|---|---|
| No build packages are installed | the Rust image has a C compiler, which SQLite and `aws-lc-sys` (TLS, through `reqwest`) need. Building the image proves it: on arm64 on the owner's Mac, on amd64 in the `docker` job |
| `ca-certificates` | Web Push and outgoing webhooks call HTTPS addresses |
| User 10001, `/data` with mode 0700 | the server never runs as root. A folder of the host mounted on `/data` must belong to 10001 |
| `/data` is the only place it writes | so `--read-only --tmpfs /tmp` works, and the smoke test runs it that way |

Try it: `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo`. Open http://localhost:8484 and pick a person.
Ctrl+C stops the demo and discards its data. For a server you keep, follow the [README](../../README.md#run-it-for-your-team).

`deploy/docker/smoke.sh`, used by both workflows:

```bash
#!/usr/bin/env bash
# Starts an image the strict way (read-only, one volume) and checks that it works, keeps its data and reads its file. On Linux:
# elsewhere a file that is mounted has another owner than it has on the machine.
#   deploy/docker/smoke.sh moot:ci
set -euo pipefail
image="$1"
name="moot-smoke-$$"
work="$(mktemp -d)"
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
logs ", data in /data"

docker restart --time 30 "$name" > /dev/null   # and it starts on its own data
wait_healthy

# ---- With a file that has only the address in it: the data stays where it is, and a command there knows both
echo 'url = "https://chat.example.com"' > "$work/config.toml"
chmod 644 "$work/config.toml"
start --volume "$work/config.toml:/etc/moot/config.toml:ro" "$image"
says '"open_url":"https://chat.example.com"'
logs "settings in /etc/moot/config.toml, data in /data"
settings="$(docker exec "$name" moot config)"
grep --quiet '^url = "https://chat.example.com" *# line 1$' <<< "$settings" || fail "$settings"
grep --quiet '^data = "/data" *# MOOT_DATA$' <<< "$settings" || fail "$settings"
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
oidc_name = "Harbour ID"
EOF
echo not-a-real-secret > "$work/oidc-secret"
chmod 600 "$work/oidc-secret"
secret=(--volume "$work/config.toml:/etc/moot/config.toml:ro" --volume "$work/oidc-secret:/run/secrets/oidc-secret:ro")
refuses "moot cannot read /run/secrets/oidc-secret. It runs as the user moot (10001). Give the file to that user." \
  "${secret[@]}" "$image"
docker run --rm --user 0 --entrypoint sh --volume "$work:/w" "$image" -c 'chown 10001 /w/oidc-secret && chmod 400 /w/oidc-secret'
start "${secret[@]}" "$image"
says '"provider":"Harbour ID"'

echo "smoke test passed: $image"
```

`deploy/compose/docker-compose.yml` ships in 0.9.0. CI uses a local certificate. The [public HTTPS trial](../../work/epics/M6-release.md#m6-03-compose-with-caddy-and-the-pages-for-a-host) is planned for M6.

```yaml
# moot behind Caddy, which gets and renews the certificate. This file is all you need:
#
#   echo MOOT_HOST=chat.example.com > .env      # beside this file; the name people will open
#   docker compose up --wait --wait-timeout 60 && docker compose exec moot moot setup-link
#
# Do this before the first person signs in: a passkey belongs to the name.
# The name must already point at this machine, with ports 80 and 443 open.
name: moot

services:
  moot:
    image: ghcr.io/helico-tech/moot:${MOOT_VERSION:-latest}
    environment:
      MOOT_URL: https://${MOOT_HOST:?put MOOT_HOST=<the name people open> in .env}
    volumes:
      - moot-data:/data
      # Other settings: make config.toml beside this file first, and then take the # away.
      # - ./config.toml:/etc/moot/config.toml:ro
    # The secret of a login provider. In config.toml: oidc_client_secret_file = "/run/secrets/oidc-secret". moot is the user 10001,
    # and the file must be readable for it: sudo chown 10001 oidc-secret && sudo chmod 400 oidc-secret
    # secrets: [oidc-secret]
    read_only: true
    tmpfs: [/tmp]
    stop_grace_period: 30s
    logging: &logging
      driver: json-file
      options:
        max-size: "10m"
        max-file: "5"
    restart: unless-stopped

  caddy:
    image: caddy:2
    command: caddy reverse-proxy --from ${MOOT_HOST} --to moot:8484
    depends_on:
      moot:
        condition: service_healthy
    ports: ["80:80", "443:443", "443:443/udp"]
    volumes:
      - caddy-data:/data   # the certificate
    logging: *logging
    restart: unless-stopped

volumes:
  moot-data:
  caddy-data:

# secrets:
#   oidc-secret:
#     file: ./oidc-secret
```

Caddy passes `Host` and WebSockets through, has no upload limit and needs no Caddyfile here. moot has no
published port of its own: only Caddy reaches it. Add `/deploy/compose/.env` to `.gitignore`.

**The settings** are in `/etc/moot/config.toml` in the container ([where the file is](settings.md#3-the-order), [all of them](settings.md#2-the-table)).
Without compose: `-v "$PWD/config.toml:/etc/moot/config.toml:ro"` at `docker run`. It is the same moot with the same data, because the image sets `MOOT_DATA`
and `MOOT_ADDR`, and a variable beats the file: so `data` and `addr` in it do nothing. The other way are variables, under `environment`. In the
compose file `MOOT_URL` is one, made of the name that Caddy needs too.

- After a change: `docker compose run --rm --no-deps moot config > /dev/null && docker compose restart moot`. The first half tries the file in a
  container of its own, so a wrong one leaves alone what runs.
- `docker compose exec moot moot config` shows what counts, and `docker compose logs moot` why moot does not start. A file that is not there when the
  container is made becomes a folder: moot says so.
- [The secret](settings.md#5-secrets) keeps the owner that it has on the machine, and so do its rights. That is what the `chown` is for.

The end-to-end scenario E6-03 needs the last released binary. On Linux and in CI it is `/usr/local/bin/moot` in the image
(`docker create`, then `docker cp`), on a Mac the installed Homebrew one, and `MOOT_LAST_BIN` names another
([testing.md, section 4.4](testing.md#44-scenarios)).

## 8. Running it for real

Where it can run, and what each place needs, is in [hosting.md](hosting.md). This section is for whoever has a machine of their own.

`moot serve` runs in the foreground. To keep it running, use Homebrew, systemd or Docker. Check the process with
`brew services info moot`, `systemctl status moot` or `docker ps -a`. In a terminal, Ctrl+C stops it cleanly.

### The data folder

| Installed with | Data | Log |
|---|---|---|
| Homebrew | `~/Library/Application Support/moot` | `$(brew --prefix)/var/log/moot/moot.log` |
| Docker | the volume `moot-data`, at `/data` | `docker compose logs moot` |
| By hand | the same on a Mac; `~/.local/share/moot` on Linux | the terminal |
| `moot.service` (0.5.0) | `/var/lib/moot` | `journalctl -u moot` |

With SQLite and local uploads it holds `server.db`, `nowhere.db` (empty, and new at each start), `moot.lock`, and for each workspace `workspaces/<id>/` with `moot.db` and `files/` (`<id>.new/` while it is being made); beside each database a
`-wal` and a `-shm`, and after an upgrade a copy such as `moot.db.v<number>`. Everything is in it: accounts, the public halves of
passkeys, messages, the push keys. Never copy a database alone from a running server: the newest messages are in its `-wal`. Which
folder is which workspace? See the server's settings or run `sqlite3 server.db 'SELECT id, address FROM workspaces'`.
The folder must be on a local disk, not on a network share or in a synced folder.

### Find a line in the log

A server admin can check the running server with `moot server check` and look up a request number with
`moot server list-problems --request 7k2m9xqd`. Both need a server token that may manage. Sign in with
`moot login https://chat.example.com`, using your server's address. If your last workspace is on another server, add
`--server https://chat.example.com` to each check.

Even when moot has stopped, you can search the logs on the host. Replace `7k2m9xqd` with the number under the error:

| Where | Find the number |
|---|---|
| `log_file = "/var/log/moot/moot.log"` | `grep -F 7k2m9xqd /var/log/moot/moot.log*` |
| Homebrew | `grep -F 7k2m9xqd "$(brew --prefix)/var/log/moot/moot.log"*` |
| systemd | `journalctl -u moot -o cat \| grep 7k2m9xqd` |
| Docker Compose | `docker compose logs --no-log-prefix moot \| grep 7k2m9xqd` |
| `docker run --name moot` | `docker logs moot 2>&1 \| grep 7k2m9xqd` |
| Kubernetes (from 0.9.0) | `kubectl logs moot-0 \| grep 7k2m9xqd`. After a restart try again with `--previous`. Each shows only the newest file, usually 10 MB at most |

By hand, `moot serve` writes to the terminal. With `log_file` in `config.toml` or the file set by [Homebrew](#5-homebrew),
moot keeps up to five files, 50 MB together unless you set `log_size`. It begins a new one at a fifth of that size or a new month,
and removes files last written more than 60 days ago.

**Docker's default log can grow without limit.** With `docker run` add `--log-driver json-file --log-opt max-size=10m --log-opt max-file=5`.
[The compose file](#7-docker) does the same for moot and Caddy. With systemd, Kubernetes and Cloudflare, choose how long to keep logs
in the journal, the kubelet or Cloudflare, respectively.

To find recent warnings and errors with systemd, use `journalctl -u moot -p warning --since '2 hours ago'`.
[What each line means and what to do](log.md#11-the-events).

### The settings

They are in one file, `config.toml`. The commands beside the server, such as `moot sign-in-link`, read it too.

```toml
url = "https://chat.example.com"
max_upload = "100MB"
```

| Installed with | The file | After a change |
|---|---|---|
| Homebrew | `~/.config/moot/config.toml` | `moot config --config ~/.config/moot/config.toml > /dev/null && brew services stop moot && brew services run moot` |
| Docker | `/etc/moot/config.toml` in the container, mounted | `docker compose run --rm --no-deps moot config > /dev/null && docker compose restart moot` |
| By hand | `~/.config/moot/config.toml` | start it again |
| `moot.service` | `/etc/moot/config.toml` | `moot config --config /etc/moot/config.toml > /dev/null && systemctl restart moot` |

**With `moot.service` it needs one line more: `data = "/var/lib/moot"`.** The unit tells that only to the service. Without the line
`moot setup-link` and `moot sign-in-link`, as root, look in root's home folder and find no moot. Do not type `--data` in its place: then moot
reads no file, and the link is for `localhost`.

[Which file counts](settings.md#3-the-order) and [all that can be in it](settings.md#2-the-table). The first half of each line says what is
wrong in the file, and then nothing is restarted. At the start the log has a line that names the file: `server.starting` with "settings in …, data in …".
The lines after it, `server.setting`, say what looks wrong with the settings: a variable that beats a line, a name with a typing mistake, a secret that
others can read.

**The other way are variables:** `MOOT_URL` for `url`, `MOOT_MAX_UPLOAD` for `max_upload`. They stand in `~/.homebrew/services/moot.env`,
in `/etc/moot.env`, or under `environment` in the compose file. A variable beats the file. Nobody who has them needs to move.

### Prometheus

By default moot opens no port for metrics. If Prometheus runs on the same machine, add `metrics = "127.0.0.1:9464"`
to `config.toml` and [restart moot](#the-settings). Check `curl http://127.0.0.1:9464/metrics`.
In a container use `metrics = "0.0.0.0:9464"` and let Prometheus reach `moot:9464` on the private network.
**Do not publish this port to the world.** Anyone who can reach it can read it, without signing in.

Add the job and the rule file to `prometheus.yml`:

```yaml
scrape_configs:
  - job_name: moot
    scrape_interval: 30s
    static_configs:
      - targets: ["127.0.0.1:9464"]
rule_files: ["moot.rules.yml"]
```

In `moot.rules.yml`, four alerts to start with:

```yaml
groups:
  - name: moot
    rules:
      - alert: MootDown
        expr: up{job="moot"} == 0
        for: 2m
      - alert: MootWrong
        expr: moot_wrong{job="moot"} == 1
        for: 10m
      - alert: MootDatabaseWait
        expr: histogram_quantile(0.95, rate(moot_db_wait_seconds_bucket{job="moot"}[5m])) > 0.25
        for: 10m
      - alert: MootManyWrongKeys
        expr: sum by (instance) (increase(moot_wrong_keys_total{job="moot"}[10m])) >= 20
```

The first means Prometheus cannot reach moot. For the second, `what` says which problem has lasted ten minutes;
`moot server check` says what to do. The third is a wait of over a quarter of a second for the database at the 95th
percentile, for reads or writes. For the last, look for a program with an old key. [All the numbers](log.md#metrics).

### Backup

**In 0.9, with SQLite and local uploads only:** stop moot and wait for it to exit. Copy the entire [data folder](#the-data-folder)
or snapshot the whole data volume, then restart moot. Keep the copy private and off the server. Save settings and secrets separately.
Never copy just the `.db` files. Test the copy on an isolated machine, not over the original.

A local copy misses Postgres records and objects in S3 or Azure. For those setups, plan and test recovery of the database and
uploads together. moot has no [remote recovery procedure](../../work/queue.md#follow-ups).

#### Planned for M6: online backup

`moot backup` is **not in 0.9**. The following [design](../../work/epics/M6-release.md#m6-01-backup-and-restore) and restore examples
are for SQLite and local uploads only.

`moot backup <folder>` will run beside the server, any time. It:

1. refuses when `<folder>` exists, and writes into `<folder>.part` with mode 0700;
2. for each workspace runs `VACUUM INTO` for its `moot.db`: one consistent moment, no `-wal` file, `user_version` kept. Then the
   same for `server.db`. When that copy names a workspace that is ready and not copied yet, because it was made meanwhile, it copies
   that one and then `server.db` again, until none is missing. So `server.db` is always the **last** copy, and every account that a
   workspace names is in it. Two databases of slightly different moments are no trouble: the next start puts right what differs
   ([contract.md](contract.md#when-a-write-needs-both-databases));
3. starts the events of each copied workspace over, in one transaction (the SQL is in
   [contract.md, section 5](contract.md#stored-events)): one
   event with a `seq` far above the newest, all others gone. So a tab that was open during a restore can never take an old
   place for a new one: it gets a `reset`;
4. copies every upload that these copies name. One that was deleted meanwhile is skipped and counted on stderr;
5. renames `<folder>.part` to `<folder>` and prints the folder, a line for each workspace with the number of messages and files,
   and the size.

So a folder without `.part` is a whole backup. It has the same shape as a data folder. moot deletes no old
backups and has no schedule of its own. Every night at three, with cron:

```
0 3 * * * /opt/homebrew/bin/moot backup --data "$HOME/Library/Application Support/moot" "$HOME/backups/moot-$(date +\%F)"
```

With Docker, in the folder of the compose file:

```sh
docker compose exec moot moot backup /data/backup-2026-12-30
docker compose cp moot:/data/backup-2026-12-30 . && docker compose exec moot rm -r /data/backup-2026-12-30
```

The same every night. It needs free room for one more copy of your data:

```
0 3 * * * cd /srv/moot && d=backup-$(date +\%F) && docker compose exec -T moot moot backup /data/$d && docker compose cp moot:/data/$d . && docker compose exec -T moot rm -r "/data/${d:?}"
```

A backup has everyone's private messages, of every workspace, and the webhook signing keys. There is nothing in it to sign in
with. Keep it as safe as the
server, on another machine.

### Restore

**Planned for M6, not 0.9:** these examples use the output of `moot backup`. Stop the server, put the backup in the place of the data folder, start it.

```sh
brew services stop moot
cd ~/Library/"Application Support"
mv moot moot-old
cp -R ~/backups/moot-2026-12-30 moot
brew services run moot
```

```sh
docker compose stop moot
docker compose run --rm --no-deps -v "$PWD/backup-2026-12-30:/backup:ro" --user 0 --entrypoint sh moot \
  -c 'mkdir /data/old && mv /data/server.db* /data/workspaces /data/old/ && cp -R /backup/. /data/ && chown -R 10001:10001 /data'
docker compose start moot
```

People sign in as before, at the same address; at another one everybody needs a sign-in link ([below](#when-the-address-changes)).
What came after the backup is gone. **So is what you took away since then:** removed passkeys, ended sessions and revoked tokens
work again, and people you deactivated are back in. Do that again first, before you tell the others. Not one workspace alone: its
people are in `server.db`. Open tabs get a `reset` ([contract.md](contract.md#the-stream)) and load everything again.

### Upgrades

The database copies and rollback steps below are for SQLite and local uploads only. [Back up](#backup) before upgrading.

- `moot serve` applies all new migrations at start, before it listens, in one transaction for each database. If one fails, that
  database is as it was and the server stops with the error; the next start goes on with the ones that are left.
- Before that it copies each database that already has tables and needs a change: `VACUUM INTO 'moot.db.v<old number>'` beside it
  (`server.db.v<old number>` for the server's), in
  place of an earlier copy of that number, with its events started over as in a backup. If the copy fails, the server
  stops and changes nothing. The number is the database's version (`PRAGMA user_version`), not moot's.
- **Going back:** stop the server; for each database that has such a copy move the copy to its place and remove its `-wal` and
  `-shm`; start the old
  version. What was written after the upgrade is gone. Uploads stay. What you took away after it is back, as after a restore: do
  that again first.
  A workspace that was made after the upgrade has no copy and cannot go back: the old moot refuses its database. Take it out before
  you start, folder and rows, here for the one with the id 3 (its messages stay in the folder, for the newer moot):

  ```sh
  mv workspaces/3 ../moot-workspace-3
  sqlite3 server.db 'DELETE FROM memberships WHERE workspace_id = 3; DELETE FROM workspaces WHERE id = 3'
  ```

  A workspace that was deleted after the upgrade is there again. When its folder is gone already, the old moot does not start and says
  that its data is missing: the same second line takes its row out.
- **Going back from 0.8.0 to 0.7.0:** a project made with 0.8.0 needs the 0.7.0 file too: `.moot/settings`, with one
  line that has the port of `.moot/config.toml`, such as `MOOT_ADDR=127.0.0.1:20417`. One that an older moot made still has it. Everywhere
  else an older moot does not read `config.toml`: give it the same settings as variables.
- A database that is missing stops the start as well: moot never makes an empty one in its place
  ([contract.md](contract.md#when-a-write-needs-both-databases)).
- A database from a newer moot is refused and not changed: `This data is from
  a newer moot (database version 7, this moot knows 6). Install the newer version, or restore a backup.` Exit
  code 1.
- Any version from 0.4.0 on can be skipped: 0.4.0 to 1.0.0 in one step works.
- **From 0.3.0 or older to 0.4.0 or newer nothing is carried over**: moot starts new. What was there is moved, untouched, to
  `before-0.4.0/` in the data folder ([contract.md](contract.md#a-folder-from-before-040)). To look at it:
  `moot serve --data <folder>/before-0.4.0` with a moot from before 0.4.0. To be rid of it, delete that folder.
- Open tabs reconnect and offer to reload ([ui.md](ui.md)). From before 0.7.0 to 0.7.0 or newer they also say that something
  broke, because the answers have other names: Reload helps, and the text that somebody was writing is still there.
- Docker: `docker compose pull && docker compose up --detach`. Homebrew: section 5. With systemd: put the
  new program in the place of the old one with `install`, then `systemctl restart moot`.

### HTTPS in front

moot speaks plain HTTP. At `http://localhost:8484`, on the machine itself, that is fine. Everybody else needs HTTPS and a name,
because browsers allow passkeys only there: not on plain HTTP in an office, and not on an IP address, also not with a certificate.
Put one of these in front, on the same machine, and set [`url`](#the-settings) to the address they open: links, passkeys, the secure cookie
and Web Push follow from it.

| | For | Do |
|---|---|---|
| Caddy | a server with a public name | the compose file, or `chat.example.com { reverse_proxy 127.0.0.1:8484 }` in a Caddyfile |
| `tailscale serve` | a team that shares a tailnet; nothing is open to the internet | `tailscale serve --bg 8484`, then `url = "https://<machine>.<tailnet>.ts.net"`. The whole machine has one name: see point 8 of the checklist |
| Cloudflare Tunnel | a machine at home or in an office, with no open port | below. Cloudflare decrypts the traffic, and takes uploads up to 100 MB on its Free and Pro plans |

```sh
cloudflared tunnel login
cloudflared tunnel create moot
cloudflared tunnel route dns moot chat.example.com
# ~/.cloudflared/config.yml:  url: http://127.0.0.1:8484  ·  tunnel: <id>  ·  credentials-file: <path printed above>
cloudflared tunnel run moot
```

All three do what moot needs from a proxy. Any other one must pass `Host` and `Origin` unchanged, pass WebSocket
upgrades on `/<workspace>/api/v1/events` and keep a socket open for 30 quiet seconds (the server pings every 15), allow bodies as
large as `max_upload`, set `X-Forwarded-Proto`, and add the visitor's address as the last entry of
`X-Forwarded-For`. The limits on sign-in count per address, so without that one person's mistakes block everyone.

`addr = "0.0.0.0:8484"` without HTTPS lets nobody in: moot says so when it starts, and so does the page. Use it only for a proxy
on another machine, over a network where you trust every
machine.

### A login provider

People sign in with a passkey. If they have an account somewhere already, at Google, Microsoft, Keycloak, Authentik or whatever else
speaks OpenID Connect, moot can let them in with that too. One provider per server, beside passkeys and never in their place.
Nobody has tried it with a real provider yet, only the tests with made-up ones ([the issue](../../work/issues/a-real-login-provider.md)).

1. Set `url` first: the provider sends people back to it.
2. At the provider, register an application of the kind "web" with a secret. Its redirect address is
   `<url>/oidc/callback`, such as `https://chat.example.com/oidc/callback`.
3. Put the secret in a file of its own, which only moot can read, and all four into [`config.toml`](#the-settings). Then restart moot.

```toml
oidc_issuer = "https://id.example.com"           # to the letter as the provider writes it, also a slash at the end
oidc_client_id = "moot"
oidc_client_secret_file = "~/.config/moot/oidc-secret"
oidc_name = "Harbour ID"                         # the button: Sign in with Harbour ID
```

| Installed with | `oidc_client_secret_file` | And |
|---|---|---|
| Homebrew, by hand | `~/.config/moot/oidc-secret` | `chmod 600 ~/.config/moot/oidc-secret` |
| Docker | `/run/secrets/oidc-secret` | [the lines in the compose file](#7-docker), with the `chown` |
| `moot.service` | `/run/credentials/moot.service/oidc` | the secret in `/etc/moot/oidc-secret`, with `chmod 600`. Take the `#` away before `LoadCredential` in `/etc/systemd/system/moot.service`, then `systemctl daemon-reload` |

As variables: `MOOT_OIDC_ISSUER` and the others, and `MOOT_OIDC_CLIENT_SECRET` with the secret itself. Then it is in the environment of the
program, where a file is safer. Whoever can read the file with the variables has the secret, and moot cannot warn you there. So close it:
`chmod 600 /etc/moot.env` as root, for systemd reads it as root, or `chmod 600 ~/.homebrew/services/moot.env`.

`<issuer>/.well-known/openid-configuration` must open in a browser, and `issuer` in it is what you write here. The server itself has
to reach that address too. When it does not work, the log says why.

- **An account there is no way in by itself.** A new person needs an invite, and presses "Sign in with Harbour ID" there. Somebody
  who has a passkey already connects it in Settings, Account.
- **When somebody leaves**, taking their account away at the provider does not sign them out of moot. They stay signed in until
  their session ends, 90 days after they last used it, or somebody acts: deactivate them in each workspace, as in point 10 of
  the checklist. moot takes no groups and no roles from the provider.
- **Whoever has no passkey signs in there again** before they add a device or a token. For that the provider has to say when it last
  asked them (`auth_time`). The standard wants that, and not all do it by themselves. At Google one switches `auth_time` on in the
  security settings of the application; at Microsoft one adds it to the ID token as an optional claim. Without it people get ten
  minutes after they join: make a passkey then. Later a server admin makes them a sign-in link.
- **When you take the settings away**, or name another provider, whoever has a passkey goes on with that. The others need a
  sign-in link, from the server settings. Those who are signed in still stay so, but without such a link they cannot make a passkey, a
  token or a link for another device.

### When the address changes

A passkey belongs to the host name it was made at. Nobody can move it, moot neither. So choose the name before you invite people.
When it changes all the same, also from `localhost` to a real one:

1. Set the new [`url`](#the-settings) and restart moot. Everything is still there; nobody is signed in.
2. `moot sign-in-link <your handle>` on the server prints a link. Open it and make a passkey. When the address is not in `config.toml` but
   in the variables of a service, the terminal does not know it: add `--url https://chat.example.com`.
3. In the server's settings, under People, make a link for each of the others and send it to them.

moot signs people in at one name only, so at the old one nobody gets in any more, also when it still leads to moot. Set it back, and
the old passkeys work again.

### Checklist for a host

1. HTTPS is in front and `url` is the address people open. An invite link shows that address.
2. `http://<public address>:8484` does not answer from outside.
3. The data folder is on a local disk with room for the uploads, and the disk is encrypted. No workspace has a quota: one
   that fills the disk stops the others too, so something watches how much is free.
4. You keep a [backup](#backup) on another machine and have tested recovery of both messages and uploads.
5. Something watches `https://chat.example.com/healthz`.
6. There are two server admins, and two owners in each workspace. Everybody has a passkey on two devices, or one that their
   devices share. When nobody can get in: `moot sign-in-link <handle>` on the server, with Docker
   `docker compose exec moot moot sign-in-link <handle>`.
7. You watch the repository's releases on GitHub, and back up before you upgrade.
8. Nothing you do not trust runs on the same host name, on any port. Browsers send moot's sign-in cookie to every port of
   a name, and a page there could ask for moot's passkeys. Give moot a name of its own when you can.
9. You know who the server admins are. They see the names of all workspaces and people, and can make a link that signs in as
   anybody.
10. When somebody leaves: first take server admin away from them in the server's settings, then deactivate them in each workspace.
    Also when you have a login provider and their account there is gone: moot does not hear of that.

## 9. The product site

Two pages at `https://moot.helico.app`: the front page below, and [`/deploy`](hosting.md#6-the-deploy-page) (M6-07), on Cloudflare
Workers static assets. No framework, no build step, no tracking, no cookies, no request to another host. ui.md section 9 has their
look. This page adds one section to the front page: what moot doesn't do. First deployed with 1.0.0.

| File in `site/` | What |
|---|---|
| `wrangler.jsonc` | below |
| `public/index.html` | the page |
| `public/deploy.html` | the deploy page |
| `public/404.html` | the mark, "This page doesn't exist", a link home |
| `public/site.css` | the layout, with ui.md's token names |
| `public/tokens.css`, `public/fonts/inter.woff2`, `public/favicon.svg` | copies from the web app (`tokens.css`; `inter-latin-wght-normal.woff2` of the Inter package, with its `OFL.txt`; the mark) |
| `public/copy.js` | the Copy button. Without it the command can still be selected |
| `public/shots/*.png` | three pictures of the app, light and dark. `just site` makes and copies them |
| `public/og.png` | 1200×630 for link previews: the wordmark on `--bg` and the headline |
| `public/robots.txt`, `public/_headers` | allow all; below |

`site/wrangler.jsonc`:

```jsonc
{
  // Static site on Cloudflare Workers: no code, only the files in public/.
  "name": "moot-site",
  "compatibility_date": "2026-12-01",
  "assets": { "directory": "./public", "not_found_handling": "404-page" },
  // Cloudflare makes the DNS record and the certificate for this name.
  "routes": [{ "pattern": "moot.helico.app", "custom_domain": true }],
  "workers_dev": false,
  "preview_urls": false
}
```

`site/public/_headers`:

```
/*
  Content-Security-Policy: default-src 'none'; img-src 'self'; style-src 'self'; font-src 'self'; script-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin

/fonts/*
  Cache-Control: public, max-age=31536000, immutable
```

**The page**, top to bottom, at most 1040 px wide:

| Section | Holds | Words |
|---|---|---|
| Top | wordmark; link to GitHub | |
| Headline | h1, one sentence, the command in a copy field, one line below it | "Team chat you run yourself." · "moot is one program and one folder of data, on a machine you pick. People use it in the browser." · `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo` · "Open http://localhost:8484 and pick who you want to be." |
| Picture | `conversation--thread-open--desktop`, light or dark to match the visitor | alt text says what is in it |
| Seven facts | seven short paragraphs, each with a bold start; the picture `conversation--long--phone` beside them on wide screens | "Yours." one binary, one folder, no account elsewhere · "All your teams." a workspace for each on one server, and one sign-in for all · "What you expect." channels, threads, direct messages, reactions, files, search · "One folder to back up." SQLite and your files; no other service · "Agents are users too." each action is there for the browser, the CLI, HTTP and MCP · "Desktop and phone." one web app that can be installed, light and dark · "Open source." MIT or Apache-2.0 |
| What it doesn't do | five lines from vision.md | "No calls. No passwords: you sign in with a passkey. No end-to-end encryption: the server can read what is on it. No phone app from a store. No channels shared between teams." |
| How to run it | one command to look at the demo, and a link to `/deploy` | "Put it on Cloudflare, your own server or in Kubernetes." with only the places that are on that page |
| Footer | licence, GitHub, "Made by Helico" with a link | |

**Rules for the words**

- ui.md section 8 holds here too. Say what it does, in short sentences, and stop.
- No superlatives, no "simple", "powerful", "modern" or "blazing", no comparison with other products, no numbers
  that no test measures, no invented quotes or users.
- Every sentence is true of the newest release. Check each one against it before a deploy. What is not built yet is left
  out until it is.
- No version number and no Homebrew command (the tap is private).

**Pictures** are the screenshot suite's own ([ui.md](ui.md), section 10), unedited. `just site` takes the desktop ones again at 2× (2880×1800)
through the same suite and shows them at 1040 px; the phone is shown at 390 px of its 780. Both themes with `<picture>` and `prefers-color-scheme`. Every `<img>` has `width`, `height` and `alt`; all but the
first have `loading="lazy"`. The third picture, `search--results--desktop`, is for the README.

**Check.** `just site` makes fresh pictures, starts the site with
`npx --yes wrangler@4 dev --config site/wrangler.jsonc --port 8788`, photographs `/`, `/deploy` and `/nothing` in full length
(desktop and phone, light and dark) into `target/shots/site/`, and runs the UX scan on them
(`e2e/shots/site.spec.ts`, the same `scan.ts`). It also fails on a request to another host and on a dead link inside
the page. Then the visual designer of testing.md section 8.3 reads the pictures, with the same bar and severities. No
deploy with a blocker or major open.

**Deploy**, from the repository root, signed in with `npx wrangler@4 login` to the account that holds `helico.app`:

```sh
npx --yes wrangler@4 deploy --config site/wrangler.jsonc
curl -fsS -o /dev/null -w '%{http_code}\n' https://moot.helico.app/       # 200
```

The first deploy makes the DNS record and the certificate. Going back: `npx wrangler@4 rollback --config
site/wrangler.jsonc`. CI never deploys the site, so no Cloudflare key is stored on GitHub.

## 10. The README

At most two screens. It says only what works in the newest release.

| Section | Holds |
|---|---|
| Title | the wordmark, "Team chat a small team hosts for itself.", one line: one binary, one folder of data, no other service |
| Picture | `site/public/shots/conversation--thread-open--desktop`, light and dark with `<picture>` |
| What it does | six lines, as on the site, then one line that links to "Not building" in vision.md |
| Try it | `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo`, and how to sign in to the demo |
| Run it for your team | the program to download (0.5.0), the button for Cloudflare once the native deployment ships, and from 1.0.0 a link to the deploy page; the compose command and `moot setup-link`; "Build from source": `git clone`, `just web`, `cargo install --locked --path crates/moot` (the web app must be built first). No Homebrew while the tap is private |
| Look after it | backup, upgrade, HTTPS, a new address, somebody who lost their passkeys: one line each, linking to section 8 of this page |
| Use it from a program | `moot login <url>/<workspace>`, `moot send`, `moot watch`; the MCP address; "From a program" with the `curl` line of the document and a link to `docs/openapi.json`; webhooks; `skills/moot/`, the skill for Claude Code (M5-08). Each from the milestone that has it |
| Pictures | search and the phone |
| Work on it | `just dev`, `just ci`, then AGENTS.md and architecture.md |
| Status | the version, what is coming (work/queue.md), CHANGELOG.md |
| Security | report a problem with GitHub's private form (Security, Report a vulnerability), not in an issue |
| Licence | MIT or Apache-2.0, as you choose; contributions are under both. From 0.4.0: the binary also has webauthn-rs and crypto-glue in it, unchanged, under MPL-2.0, with a link to their source |

## Not in v1

- `.deb` and `.rpm` packages, a Homebrew bottle, an install script: the programs to download, Docker and Homebrew cover the
  people we build for. The programs and the chart for Kubernetes are in [hosting.md](hosting.md) since
  [ADR 0005](../adr/0005-hosts.md).
- A signed or notarized Mac binary: Homebrew builds it on the Mac itself.
- Signed images, provenance files, pre-releases, nightly builds, release branches.
- A schedule, rotation or upload target inside `moot backup`: cron and the host's own tools do that.
- An "update available" notice in the app: moot calls no one.
- A docs site: the README, the deploy page and `docs/` are the documentation.
