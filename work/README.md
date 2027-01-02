# Working in parallel

## The loop

On trial since 1 January 2027, on ordinary stories. When it works, it takes the place of the claims and hand-overs below.

1. **Start.** One worker per story, in a worktree of its own, at most four at once:

   ```sh
   orca orchestration worker-start --environment local --agent pi --model openai/gpt-6.2-sol --effort medium \
     --worktree new-child --name <story> --base-branch <milestone branch> --spec-file <brief>
   ```

   The brief has at most 30 lines: the goal, what done means, the files and the sections to start from, and what is known already. Never "read the architecture".
2. **Build.** The worker runs `just check <milestone branch>`, commits, pushes and opens a draft pull request against the milestone branch. It starts no agents
   and merges no other story.
3. **Test.** GitHub runs everything. `gh pr checks <number> --watch` waits without tokens. On red the same worker gets the failing lines, not the log.
4. **Review.** Only for what can do harm: signing in, rights, storage, migrations, deleting, live events, the API. One `/code-review high` on the pull request by a model
   of the other family. What it finds becomes a test.
5. **Merge.** `gh pr merge <number> --merge` when `passed` is green and the review has nothing serious.
6. **Release.** The full suites on the exact commit, `just speed` on a quiet Mac, `/code-review` and `/security-review` of everything since the last release.

| Work | Model | Effort |
|---|---|---|
| Ordinary stories, tests, CI, scripts | `openai/gpt-6.2-sol` with Pi | medium |
| Risky or hard stories, and what failed twice | `openai/gpt-6.3-astra` with Pi | high |
| Reviews | `claude-opus-5-6` | high |
| Coordinating; design review of changed screens | `claude-opus-5-6` | medium |

State lives in the queue and the pull requests, so a coordinator can stop at any time and a new one can go on. Start a new one each day, and before its context is over 100k tokens.

Read [queue.md](queue.md) for release order and the epic for dependencies and acceptance criteria. Main holds the shared plan. A milestone integration branch holds unreleased implementation. A story marked done can be integrated there without being released; its progress note must name that branch.

## Claim a story

1. One coordinator owns the milestone integration branch and updates `work/progress.json` using `scripts/progress.mjs`. Workers report progress to that coordinator. The JSON file is not a lock, and copies in separate worktrees are not competing sources of truth.
2. Before assigning work, inspect `git worktree list`, the relevant branches and each existing worktree's `git status --short`. Check ancestry against the integration branch. Existing work is resumed with its owner's agreement, not rebuilt in another worktree. Reserve story and ADR numbers centrally too.
3. Assign an owner/session, story, dependencies, expected shared files and an exact integration commit. Run only stories whose dependencies are integrated. Serialize changes to shared interfaces and migrations; separate worktrees do not remove those conflicts.
4. For a new story, claim and create its worktree with the tracked helper:

   ```sh
   sh scripts/lane.sh claim M5.5-08 session-alex <integration-commit>
   ```

   The helper records the claim in the shared Git directory, atomically, and creates `lane/M5.5-08` under `.worktrees/`. Every session in this repository uses the same claim store, including sessions started from linked worktrees. A duplicate claim fails. Use a distinct owner name for each session.

   Existing worktrees remain where they are. The helper does not adopt them. The coordinator must verify ownership before assigning an existing worktree; never run two writers there. Git claims are local to this clone, so separate clones need the same coordinator to assign work.

The claim is complete when the coordinator has the owner, branch, path and base commit, and the worker confirms its working directory. Branch names and claims do not grant permission to publish or release.

## Build and hand back

- Work only in the assigned worktree. Commit the story changes there. Record the base commit, final commit, tests run, unresolved findings and shared files changed in the handback.
- Keep build outputs and dependencies per worktree. Use temporary data folders and distinct ports for test servers. Never point tests at a real installation. Serialize expensive browser and performance suites when machine resources would skew results.
- Run `just check` while you work, and push as soon as it builds, as a draft pull request or to `try/<story>`. GitHub runs the full suites on many machines at once, for free and
  without tokens. Do not repeat a full suite here. Wait with `gh run watch <id> --exit-status` in the background, never by asking again and again.
- To find what fails now and then, push to `try/stress`: GitHub runs each browser test on the Worker five times, and the Rust tests and the Worker checks again on a busy machine.
  It also does that each night with `main`. Look at the last night before you start a release, and do not repeat whole files on the Mac.
- While iterating on the Worker, run only the affected checks and use a quick build in its own target directory: `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_PROFILE_RELEASE_INCREMENTAL=true`. Unset these for the final full check, sizes and timings.
- Workers leave the shared queue, progress file and release status to the coordinator. Propose planning changes in the handback. An independent reviewer checks the final diff and connected code before integration.
- If a session ends, retain its claim until a coordinator checks the branch, uncommitted changes and whether the session still runs. A stale claim is not permission to discard work. Use explicit handoff rather than automatic timeout or takeover.

## Integrate and release

1. The coordinator integrates one reviewed story at a time in the integration worktree, preserving a known base. Resolve conflicts there and rerun affected checks. Avoid rebasing branches another session is using.
2. Update progress only after verifying the integrated commit. `doing` means work started; `review` means awaiting review or integration; `done` means the acceptance criteria are met and the work is integrated in the named branch. `released` means the milestone release actually happened. Record outstanding checks rather than inventing passed gates.
3. Test the combined milestone with `just ci` and its release gates. Merge the reviewed milestone into main only when ready; reconcile planning changes that landed on main while the milestone was built. Preserve newer plans for later releases.
4. Once the worker has stopped and the handback is accepted, release its claim:

   ```sh
   sh scripts/lane.sh release M5.5-08 session-alex
   ```

   This releases ownership only. It leaves the branch and worktree intact. Remove them separately only after checking that the worktree is clean and its commits are in the intended integration branch. Keep any uncommitted work, even if its branch is merged.

Shared refs and stashes belong to all worktrees. Use normal commits and explicit merges; no force pushes, shared stash shortcuts or cleanup of another session's work. One coordinator owns the integration worktree for the duration of a handoff, including updates to this procedure.

## Improve the loop

[loop.md](loop.md) has a line per release, which `just stats <last tag> --record <version>` writes. Look at the worst number and change one thing for the next release.
Undo it when that release is not better. A fault that got through to a user or a later story gets an issue with the label `escaped` and a test. A new rule or script takes
the place of an old one.
