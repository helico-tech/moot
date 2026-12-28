# Planning reconciliation

Checked on 28 December 2026. This is a snapshot, not a live ownership list. Recheck branches and working directories before resuming work; the procedure is in [README.md](README.md).

**Integration update:** The verified 0.8.0 implementation joined main after this snapshot. The storage plan and ADR 0011 remain the basis of 0.9.0. See [progress](progress.json) for the release status.

## 0.8.0 was built on a milestone branch

Main was at `ec3c22bb`; `lane/M5.3-all` was at `f0aaf4cd`. Main is an ancestor of that integration commit. No implementation was merged as part of this reconciliation.

Every listed worktree was clean, and its HEAD was an ancestor of `lane/M5.3-all`:

| Story | HEAD |
|---|---|
| M5.3-10 | `9f1e166b` |
| M5.3-11 | `ec3c28a8` |
| M5.3-01 | `6e6eaed4` |
| M5.3-02 | `ee4ac343` |
| M5.3-03 | `e52b3efc` |
| M5.3-04 | `bd8f5a95` |
| M5.3-05 | `111a30a9` |
| M5.3-08 | `c937c4ec` |
| M5.3-06 | `b9c16baf` |
| M5.3-07 | `ba19df12` |

The integration worktree was clean too. Their branches are `lane/<story>`. Clean files and integrated commits do not prove that no session is using a worktree. Verify ownership before taking over.

The integration branch records these ten stories as done and M5.3-09 (release) as doing. Main's progress record now reflects that branch-specific state, rather than saying every story is todo. Existing review and test claims are attributed to the integration branch. No product tests were rerun, and no release gate was promoted to pass by this reconciliation.

The tracked epic and its configuration and logging plans were recovered from this integration branch. They describe the 0.8.0 implementation, including its project-local behavior. That behavior is deliberately removed later by [M5.5-08](epics/M5.5-storage.md#m55-08-use-serve-as-the-only-hosting-command), in 0.9.0. Do not silently rewrite the 0.8.0 plan to pretend that removal already happened.

## Before integrating 0.8.0 into main

- Preserve the newer 0.9.0 storage plan and follow-ups on main when merging queue, progress, hosting and release documents. Do not replace them with the older versions on the milestone branch.
- The ADR numbering collision is resolved: 0.8.0 keeps `0009-log.md` and `0010-settings.md`; the newer, uncommitted storage decision is now `0011-configurable-storage.md`, with its content preserved and references updated. Preserve those numbers when joining the plans.
- Inspect the milestone's remaining release checks and evidence rather than rebuilding the ten integrated stories. Once the reviewed implementation and planning changes are merged into main, complete M5.3-09 there: the release script requires main. The progress gates remain conservative until their evidence is verified.
- Plans refer to `docs/design/settings.md` and `docs/design/log.md`, which arrive with the 0.8.0 implementation. Use the existing configuration and logging plans until then. Their original statements about work not yet built and their old Cloudflare scope are historical, not current status; the current storage epic owns 0.9.0.

## 0.9.0 sequencing

M5.5-08 is the serve-only hosting story and depends on the 0.8.0 release. It precedes the upload backend and chart stories because all touch startup or configuration. The storage proof can proceed independently when its own dependencies are satisfied. The release depends on the hosting removal as well as storage and Kubernetes checks.

This inventory covered M5.3 worktrees only. Other milestone worktrees and unrelated planning branches were not audited or cleaned up.
