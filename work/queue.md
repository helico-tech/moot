# Queue

The order of the work. One milestone at a time, its stories from top to bottom unless the epic allows parallel work. Each milestone ends with a release. The status is in
[progress.json](progress.json), written only by `node scripts/progress.mjs`. Before claiming, building or integrating work, read
[the worktree procedure](README.md). Planning lives on main; unreleased implementation can live on a milestone integration branch.

| | Milestone | Version | When it ships, a person can |
|---|---|---|---|
| 1 | [M0 Skeleton](epics/M0-skeleton.md) | 0.1.0 | install moot with Homebrew or Docker, start it, and see the shell in light and dark |
| 2 | [M1 Core chat](epics/M1-core-chat.md) | 0.2.0 | set up a workspace, invite people, and talk with them live in public channels |
| 3 | [M2 Conversations](epics/M2-conversations.md) | 0.3.0 | see what is new and what is for them, answer in threads, react, and talk in private |
| 4 | [M2.5 Workspaces and passkeys](epics/M2.5-workspaces.md) | 0.4.0 | run several workspaces on one server, switch between them, and sign in to all of them once, with a passkey |
| 5 | [M3 Files and search](epics/M3-files-and-search.md) | 0.5.0 | share pictures and documents, find any message they may read, and keep a moot in a project folder |
| 6 | [M4 Notifications](epics/M4-notifications.md) | 0.6.0 | put moot on a phone, get a push for what is for them, and see who is there and who is typing |
| 7 | [M5 Agents and admin](epics/M5-agents-and-admin.md) | 0.7.0 | use moot from a terminal, a script, a webhook or an agent, and run the workspace from the browser |
| 8 | [M5.3 Configuration, logging and observability](epics/M5.3-observability.md) | 0.8.0 | configure moot in one file, diagnose failures, inspect server health and admin actions, and collect metrics |
| 9 | [M5.5 Storage and hosting](epics/M5.5-storage.md) | 0.9.0 | host with serve only, choose SQLite or Postgres and local, AWS S3 or Azure uploads; deploy with Docker Compose or Kubernetes |
| 10 | [M5.7 Configuration consistency](epics/M5.7-configuration.md) | 0.10.0 | configure ordinary startup settings through a file, environment or flag, handle secrets consistently, and follow one checked reference |
| 11 | [M5.8 Azure SAS](epics/M5.8-azure-sas.md) | 0.10.1 | use a container SAS instead of giving moot the Azure account key |
| 12 | [M5.9 Cloudflare hosting](epics/M5.9-cloudflare.md) | 0.11.0 | deploy the same moot in their own Cloudflare account and upgrade without a terminal |
| 13 | [M6 Release](epics/M6-release.md) | 1.0.0 | read what moot is at moot.helico.app and how to run it with what they have, run it behind HTTPS with one file, and upgrade safely |

The 0.8.0 implementation was integrated from `lane/M5.3-all`. See [the reconciliation record](reconciliation.md) for how the plans fit together.

M5.7 builds on the 0.9.0 [configuration and CLI reference](https://github.com/helico-tech/moot/blob/v0.9.0/docs/configuration.md). The new storage settings in TOML and flags require 0.10.0. Azure container SAS support requires 0.10.1. The M5.9 Rust proof passed on Workers Paid. The owner approved proceeding with 0.11.0 before M6.

The last story of a milestone is its release. `progress.json` marks it with `"release": true`, and it runs after the milestone's gates.

M5-11 to M5-22 and M6-08 follow [the plan for the whole API](full-api.md), with [how its documentation is made](api-docs.md) and
[the review behind it](api-review.md).

M5.3 follows two plans: [the settings](config.md) and [the log](logging.md). Its stories are built in the order 10, 11, 01, 02, each alone; then 03, 04, 05 and 08 side by side;
06 after 03 and 04, 07 after 04; 09 is the release.

The epics decide what lands when. The design pages say what it is, and name the same milestones.

## Only the owner can do

| When | What |
|---|---|
| M5.7-04 | Only if promoting hosted AWS or Azure support: authorize disposable targets for verification. Routine tests use containers. |
| M5.9-11 to 14 | [Isolated tests approved](epics/M5.9-cloudflare.md#hosted-test-approval) on `moot.helico.app` with a $5 total additional budget. Publication of 0.11.0 approved on 1 January 2027, once its gates pass. |
| M6-03 | Lend a public name and a machine for the compose test |
| M6-07 and M6-06 | Authorize disposable Cloudflare installs to verify the deploy page and the released package |
| M6-06 | Sign in to Cloudflare for the first deploy of the site |

## Issues

A finding outside a story becomes a file in `issues/` and a line here, in the place where it should be picked up.

| With | Issue |
|---|---|
| Design only, not scheduled | [Live, interactive messages in moot](../.scratch/openui/map.md) |
| Fixed in M5.7 | [A quick Back during Forward could leave moot](issues/quick-back.md) |
| after 0.11.0 | [What the security review left open on Cloudflare](issues/worker-limits-left.md) |
| when a picture hangs again | [A page hung twice after a menu opened a dialog](issues/page-hangs-from-menu.md) |
| M6-02 | [Chromium once did not show just the background on Back](issues/restored-background.md) |
| when notification delivery is revisited | [A test push](issues/test-push.md), recovered with the 0.8.0 logging plan |
| M2 | [What the design review of M0 left: minor and polish](issues/M0-design-polish.md). Each goes with the story that touches the file |
| M2 | [What the design review of M1 left: minor and polish](issues/M1-design-polish.md). Each goes with the story that touches the file |
| M2 | [Once, a tab did not go to whoever had signed in since](issues/tab-of-somebody-else.md) |
| M2 | [WebKit now and then reports a ResizeObserver loop in the message list](issues/resize-loop-webkit.md) |
| M2.5 | [On the smallest phone the button of Setup lies over a bit of Handle](issues/setup-on-a-small-phone.md) |
| M2.5 | [Once, a finger that stayed on a reaction did not open the list of who](issues/held-reaction-test.md) |
| M3 | [What the design review of M2 left: minor and polish](issues/M2-design-polish.md). Each goes with the story that touches the file |
| M3 | [What the design review of M2.5 left: minor and polish](issues/M2.5-design-polish.md). Each goes with the story that touches the file |
| M3 | [In the channel nothing leads to a reply that was not sent](issues/unsent-reply.md) |
| M4 | [What the design review of M3 left: minor and polish](issues/M3-design-polish.md). Each goes with the story that touches the file |
| M5 | [What the review of M4 left: minor and polish](issues/M4-design-polish.md). Each goes with the story that touches the file |
| M4 | [The UX scan does not see a loading line that runs off the screen](issues/scan-skeletons.md) |
| M5.3-05 | [Where the address is wrong, moot names only the variable](issues/address-names-the-variable.md) |
| M5.3-09 | [`just speed` gives up when a row is just over its budget](issues/speed-just-over.md) |
| M6-03 | [`moot watch` does not go through a proxy](issues/watch-through-a-proxy.md) |
| M5-09 | [The commands below a new token cannot be copied with a button](issues/copy-the-commands.md) |
| M5-09 | [The page where one says yes does not say until when](issues/allow-says-until-when.md) |
| M5-09 | [On a phone the arrow of the tokens of the server does not go back to Settings](issues/tokens-back-to-settings.md) |
| M5-09 | ["Turn off on all my devices" does not hold where one signs in again](issues/off-after-signing-in-again.md) |
| M5-09 | [In a direct message the bell says "Mentions", and one hears of every message](issues/bell-in-a-direct-message.md) |
| M5-09 | [Nobody has signed in with a real login provider yet](issues/a-real-login-provider.md) |
| M5.3-04 | [Show failed webhook deliveries](issues/webhook-that-does-not-arrive.md). Settings now shows the last success and failure |
| M5-09 | [What nobody has tried by hand with Claude Code](issues/by-hand-with-claude-code.md) |
| M5-09 | [The design review of M5 has no verdicts and no missions](issues/design-review-of-m5.md) |
| M6-03 | [Raise the limit of ten open workspaces](issues/open-files.md) |
| M5.9-12 | [Measure dead socket cleanup without protocol Ping](issues/worker-socket-ping.md) |
| Fixed in M5.9-07 | [One person can fill the disk of the server with uploads](issues/upload-quota.md) |
| M5.9-11, 13 | [Worker HTTPS identity and outbound addresses](issues/worker-outbound.md) |
| Fixed in M5.9-09 | [Logging more when the Server cannot write](issues/worker-temporary-log.md) |
| Fixed in M5.9-09 | [Counting repeated warnings without storing an address](issues/worker-counted-address.md) |
| Fixed in M5.9-09 | [One request had no matching log line in the full test suite](issues/missing-request-log.md) |
| Fixed in M5.9-06 | [Two native browser checks change between runs](issues/native-audio-and-unsent.md) |
| Fixed in M5.9-10 | [The local Worker checks sometimes warn about an RPC stub](issues/miniflare-rpc-stubs.md) |
| M5.9-10 | [Seven browser cases failed on the Worker on GitHub](issues/worker-browser-on-linux.md) |
| M5.9-10 | [The admission group of the routing check depends on timing](issues/routing-admission-timing.md) |
| M5.9-12 | [The server check does not say that writes are refused](issues/check-while-writes-are-refused.md) |
| when somebody has an account there | [Railway and Render](issues/railway-and-render.md) |
| the next change to how the CLI connects | [Without the system's certificates the CLI says only "builder error"](issues/no-certificates.md) |
| the next change that takes away or renames something in an answer | [A page from before an upgrade can meet answers that it cannot read](issues/old-page-new-answers.md) |
| when somebody runs moot in such a network | [A server that reaches the internet only through a proxy cannot send webhooks](issues/webhooks-behind-a-proxy.md) |
| M6-03 | [A webhook can reach an address that moot cannot see as its own](issues/addresses-that-moot-cannot-see.md) |
| before adding remote storage to Helm | [Test secret mounts, workload identity and startup before widening the chart](issues/helm-remote-storage.md) |
| the next change of `ops/allow.rs` | [A `null` with a question can hide the answer from a token that has ended](issues/null-with-a-question.md) |
| M5.5-06 | [A folder that everybody can write in lets others replace the settings, and moot does not say so](issues/folder-of-the-settings.md) |
| when it fails again | [Chromium once did not keep a page for Back](issues/back-page-not-kept-once.md) |
| after 0.11.0 | [The full health check on Cloudflare answered 503 twice, without a reason](issues/health-503-once.md) |
| after 0.11.0 | [With more than ten open workspaces the full health check on Cloudflare always fails](issues/health-many-workspaces.md) |
| after 0.11.0 | [`npm audit` warns about Wrangler in the Worker package](issues/wrangler-ws-audit.md) |
| after 0.11.0 | [A press on the arrow back can get lost while a page loads](issues/press-while-loading.md) |
