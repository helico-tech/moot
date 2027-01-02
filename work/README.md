# Working in parallel

## The loop

One coordinator, and one worker per story. State lives in the queue and the pull requests, so a coordinator can stop at any time and a new one can go on. Start a new one
each day, and before its context is over 100k tokens.

1. **Start.** One worker per story, in a worktree of its own, at most four at once:

   ```sh
   orca orchestration worker-start --environment local --agent pi --model openai/gpt-6.2-sol --effort medium \
     --worktree new-child --name <story> --base-branch <milestone branch> --spec-file <brief>
   ```

   The brief has at most 30 lines: the goal, what done means, the files and the sections to start from, and what is known already. Never "read the architecture".
2. **Build.** The worker runs `just check <milestone branch>`, commits, pushes and opens a draft pull request against the milestone branch. It starts no agents
   and merges no other story.
3. **Test.** First here, with `just check`. Then GitHub runs the Rust tests and the browser tests. `gh pr checks <number> --watch` waits without tokens. On red the same worker gets the failing
   lines, not the log.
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

Read [queue.md](queue.md) for the order and the epic for what a story depends on and when it is good. Branch names and pull requests give no permission to publish or release.

## One writer per worktree

- The coordinator gives out a story with its worktree, the commit it starts from, and the files that others also change. Look at `git worktree list` and `gh pr list` first:
  work that exists is carried on, not built again. Give out numbers of stories and ADRs in one place too.
- Side by side only when the stories do not need each other. Changes to a shared interface or a migration go one after another.
- Work only in your own worktree, with its own build output, data folder and ports. Never point a test at a real installation.
- No force push, no bare `git stash`, no cleaning up after another session. When a session ended, look at its branch and at what it did not commit before you go on with it.
- Remove a worktree only when it is clean and its commits are in the branch they were meant for.

## Test

- Run `just check` while you work. It runs what your changes touch, on this machine, and needs no tokens and no waiting for GitHub. Push when it is good.
- A push runs the minimum, on three machines: the Rust tests, the web checks and the browser tests in Chromium. Cloudflare, Safari, the pictures, and Docker, systemd and the
  download are in [full.yml](../.github/workflows/full.yml). `just full cloudflare` starts one part, when a change can break it. A release runs all of it, so nobody does it "to be sure".
- Wait with `gh run watch <id> --exit-status` in the background, never by asking again and again.
- Testing must not hold up the work. A test that fails now and then gets one repair of at most an hour. When it fails again it goes, unless it guards signing in, rights or somebody's
  data: then find the cause. Do not make the tests faster or steadier as a task of its own before 1.0.0.
- While you change the Worker, run only the checks it touches. They use a quick build (`scripts/quick.sh`); sizes, timings and `just test-cloudflare-release` use the one that ships.

## Integrate and release

1. Merge one reviewed story at a time. Solve conflicts there and run `just check` again. Do not rebase a branch that another session uses.
2. Only the coordinator writes `progress.json`, with `node scripts/progress.mjs`, and only after looking at the merged commit. `doing` is started, `review` waits for a review or
   a merge, `done` is good and merged into the branch that the note names, `released` is out. What is not checked yet is written down as that.
3. A milestone goes to main when CI is green on the whole of it. Plans that changed on main in the meantime stay. Then [the release](../docs/design/release.md#6-releasing).

## Improve the loop

[loop.md](loop.md) has a line per release, which `just stats <last tag> --record <version>` writes. Look at the worst number and change one thing for the next release.
Undo it when that release is not better. A fault that got through to a user or a later story gets an issue with the label `escaped` and a test. A new rule or script takes
the place of an old one.
