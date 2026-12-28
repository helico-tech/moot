#!/bin/sh
# Run from any worktree. Claims are shared; release keeps the branch and all files.
set -eu
LC_ALL=C
export LC_ALL

fail() { printf 'lane: %s\n' "$*" >&2; exit 1; }
usage() { fail 'usage: sh scripts/lane.sh claim <story> <owner> <base> | release <story> <owner>'; }
identifier() {
    case "$1" in
        ''|[!a-zA-Z0-9]*|*[!a-zA-Z0-9._-]*|*..*) fail 'story and owner must start with a letter or digit and use only letters, digits, dot, underscore or hyphen (no double dots)' ;;
    esac
}

[ "$#" -gt 0 ] || usage
command=$1
case "$command:$#" in claim:4|release:3) ;; *) usage ;; esac
story=$2
owner=$3
identifier "$story"
identifier "$owner"
branch=lane/$story
git check-ref-format "refs/heads/$branch" >/dev/null || fail 'invalid story branch name'
common=$(git rev-parse --git-common-dir)
common=$(CDPATH= cd -- "$common" && pwd -P)
claim=$common/moot-claims/$story
lock=$common/moot-claims/.locks/$story

# Only remove metadata we created, never Git branches or worktree files.
remove_claim=false
locked=false
cleanup() {
    if [ "$remove_claim" = true ]; then
        rm -f "$claim/owner" "$claim/base" "$claim/path"
    fi
    if [ "$remove_claim" = true ]; then rmdir "$claim"; fi
    if [ "$locked" = true ]; then rmdir "$lock"; fi
}
trap cleanup 0
trap 'exit 1' HUP INT TERM

# Keep both commands out until metadata and the claim directory are gone.
mkdir -p "$common/moot-claims/.locks"
mkdir "$lock" 2>/dev/null || fail "claim is busy: $story"
locked=true

if [ "$command" = release ]; then
    [ -d "$claim" ] && [ ! -L "$claim" ] || fail "no claim for $story"
    [ -f "$claim/owner" ] || fail "claim has no owner: $story"
    [ "$(cat "$claim/owner")" = "$owner" ] || fail "claim belongs to another owner: $story"
    remove_claim=true
    printf 'Released %s; branch and worktree retained\n' "$story"
    exit 0
fi

base=$(git rev-parse --verify --end-of-options "$4^{commit}") || fail 'base must name an existing commit'
# The first entry is the main worktree, even when called from a linked worktree.
root=$(git -c core.quotePath=false worktree list --porcelain | sed -n '1s/^worktree //p')
[ -d "$root" ] || fail 'cannot find the main repository directory'
path=$root/.worktrees/$story
mkdir "$claim" 2>/dev/null || fail "story already claimed: $story"
remove_claim=true
if git show-ref --verify --quiet "refs/heads/$branch"; then fail "branch already exists: $branch"; fi
[ ! -e "$path" ] && [ ! -L "$path" ] || fail "worktree path already exists: $path"
[ ! -L "$root/.worktrees" ] || fail '.worktrees must not be a symbolic link'
mkdir -p "$root/.worktrees" "$common/info"
# Local to this repository, and shared across its worktrees; no tracked ignore edit.
if ! grep -qxF '/.worktrees/' "$common/info/exclude" 2>/dev/null; then
    printf '\n/.worktrees/\n' >> "$common/info/exclude"
fi
printf '%s\n' "$base" > "$claim/base"
printf '%s\n' "$path" > "$claim/path"
git worktree add -b "$branch" "$path" "$base"
printf '%s\n' "$owner" > "$claim/owner"
remove_claim=false
printf 'Claimed %s for %s\nBase: %s\nWorktree: %s\n' "$story" "$owner" "$base" "$path"
