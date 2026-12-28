#!/bin/sh
# Disposable repositories only; run with: sh scripts/lane.test.sh
set -eu
lane=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)/lane.sh
sandbox=$(mktemp -d "${TMPDIR:-/tmp}/moot-lane.XXXXXX")
trap 'rm -rf "$sandbox"' 0
trap 'exit 1' HUP INT TERM
# Do not inherit the caller's repository, hooks, identity or Git configuration.
unset GIT_DIR GIT_COMMON_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_CONFIG_COUNT GIT_CONFIG_PARAMETERS
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME='Lane test' GIT_AUTHOR_EMAIL='lane@example.invalid'
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
export GIT_TERMINAL_PROMPT=0
mkdir "$sandbox/repo with spaces"
cd "$sandbox/repo with spaces"
repo=$(pwd -P)
git init -q --template=
printf 'base\n' > tracked.txt
git add tracked.txt
git commit -qm base
base=$(git rev-parse HEAD)
printf 'newer\n' > tracked.txt
git commit -qam newer
head=$(git rev-parse HEAD)
claims=$repo/.git/moot-claims

refuse() {
    if sh "$lane" "$@" > "$sandbox/refused.log" 2>&1; then
        printf 'FAIL: unexpectedly accepted: %s\n' "$*" >&2
        exit 1
    fi
}

# Explicit base, recorded ownership and shared ignore, with a dirty main worktree.
printf 'local edit\n' > tracked.txt
printf 'keep\n' > untracked.txt
sh "$lane" claim M5.5-01 session-1 "$base"
[ "$(cat "$claims/M5.5-01/owner")" = session-1 ]
[ "$(cat "$claims/M5.5-01/base")" = "$base" ]
[ "$(cat "$claims/M5.5-01/path")" = "$repo/.worktrees/M5.5-01" ]
[ "$(git -C .worktrees/M5.5-01 rev-parse HEAD)" = "$base" ]
[ "$(git -C .worktrees/M5.5-01 branch --show-current)" = lane/M5.5-01 ]
git check-ignore -q .worktrees/M5.5-01/
[ "$(git rev-parse HEAD)" = "$head" ]
[ "$(cat tracked.txt)" = 'local edit' ]
[ "$(cat untracked.txt)" = keep ]

# Other worktrees see the same claim; even the same owner cannot reclaim it.
cd .worktrees/M5.5-01
refuse claim M5.5-01 session-2 "$head"
refuse claim M5.5-01 session-1 "$head"
refuse release M5.5-01 session-2
[ "$(cat "$claims/M5.5-01/owner")" = session-1 ]
[ ! -d "$claims/.locks/M5.5-01" ]
# Both commands respect the external lock and leave another process's lock alone.
mkdir "$claims/.locks/M5.5-01"
refuse claim M5.5-01 session-1 "$head"
refuse release M5.5-01 session-1
[ -d "$claims/.locks/M5.5-01" ]
[ "$(cat "$claims/M5.5-01/owner")" = session-1 ]
rmdir "$claims/.locks/M5.5-01"
sh "$lane" claim M5.5-02 session-2 "$head"
[ "$(cat "$claims/M5.5-02/path")" = "$repo/.worktrees/M5.5-02" ]
[ "$(git -C "$repo/.worktrees/M5.5-02" rev-parse HEAD)" = "$head" ]
printf 'work in progress\n' > tracked.txt
printf 'precious\n' > new.txt
sh "$lane" release M5.5-01 session-1
[ ! -e "$claims/M5.5-01" ]
[ "$(cat tracked.txt)" = 'work in progress' ]
[ "$(cat new.txt)" = precious ]
[ "$(git rev-parse refs/heads/lane/M5.5-01)" = "$base" ]
refuse release M5.5-01 session-1
refuse claim M5.5-01 session-3 "$head"
[ ! -e "$claims/M5.5-01" ]
cd "$repo"

# Existing branches and paths are never adopted, including empty directories.
git branch lane/existing "$base"
refuse claim existing session-1 "$head"
[ ! -e "$claims/existing" ]
[ "$(git rev-parse refs/heads/lane/existing)" = "$base" ]
mkdir .worktrees/occupied
printf 'keep\n' > .worktrees/occupied/file
refuse claim occupied session-1 "$base"
[ ! -e "$claims/occupied" ]
[ "$(cat .worktrees/occupied/file)" = keep ]
mkdir .worktrees/empty
refuse claim empty session-1 "$base"
[ -d .worktrees/empty ]
ln -s "$sandbox/missing" .worktrees/symlink
refuse claim symlink session-1 "$base"
[ -L .worktrees/symlink ]

# Invalid identifiers and bases cannot create claims or escape their directory.
for story in ../escape . .. bad/name -option 'two words' 'bad..name' bad.lock; do
    refuse claim "$story" session-1 "$base"
done
refuse claim invalid-owner ../escape "$base"
refuse release M5.5-02 ../escape
refuse claim invalid-base session-1 missing-ref
refuse claim option-base session-1 --help
refuse claim missing-base session-1
[ ! -e "$claims/invalid-owner" ]
[ ! -e "$claims/invalid-base" ]
[ ! -e "$sandbox/escape" ]

# A real checkout failure may leave a branch/worktree: remove only the claim.
mkdir -p .git/hooks
printf '#!/bin/sh\nexit 1\n' > .git/hooks/post-checkout
chmod +x .git/hooks/post-checkout
refuse claim checkout-failure session-1 "$base"
[ ! -e "$claims/checkout-failure" ]
[ "$(git rev-parse refs/heads/lane/checkout-failure)" = "$base" ]
[ "$(cat .worktrees/checkout-failure/tracked.txt)" = base ]
rm .git/hooks/post-checkout

# Concurrent coordinators get exactly one winner, using the shared mkdir.
(sh "$lane" claim race session-1 "$base" > "$sandbox/race-1.log" 2>&1) &
first=$!
(sh "$lane" claim race session-2 "$base" > "$sandbox/race-2.log" 2>&1) &
second=$!
winners=0
if wait "$first"; then winners=$((winners + 1)); fi
if wait "$second"; then winners=$((winners + 1)); fi
[ "$winners" -eq 1 ]
[ "$(git -C .worktrees/race rev-parse HEAD)" = "$base" ]
# Simultaneous releases have one winner and leave no empty claim or stale lock.
owner=$(cat "$claims/race/owner")
(sh "$lane" release race "$owner" > "$sandbox/release-1.log" 2>&1) &
first=$!
(sh "$lane" release race "$owner" > "$sandbox/release-2.log" 2>&1) &
second=$!
winners=0
if wait "$first"; then winners=$((winners + 1)); fi
if wait "$second"; then winners=$((winners + 1)); fi
[ "$winners" -eq 1 ]
[ ! -e "$claims/race" ]
[ ! -e "$claims/.locks/race" ]
[ -d .worktrees/race ]
[ "$(git -C .worktrees/race rev-parse HEAD)" = "$base" ]
[ "$(git rev-parse refs/heads/lane/race)" = "$base" ]
[ "$(git rev-parse HEAD)" = "$head" ]
[ "$(cat tracked.txt)" = 'local edit' ]
[ "$(cat untracked.txt)" = keep ]
[ -z "$(git diff --cached --name-only)" ]
printf 'lane.test.sh: all checks passed\n'
