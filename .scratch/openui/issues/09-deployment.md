# What should a live deployment feel like in a busy channel?

```text
Type: prototype
Label: wayfinder:prototype
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 04, 05
```

- [What belongs to a message document?](04-document.md)
- [Who can act on a message and see each answer?](05-audience.md)

## Question

Can someone follow a pipeline, approve or cancel it and understand failure without losing their place in surrounding chat? Try rapid ticks, a stalled stage and a second viewer approving first. Can the respondent distinguish [submission, receipt and a private decline](08-delivery.md) from the shared deployment result? Check what the other viewer sees. Compare layouts built from general components, including the ordinary Markdown message beside them. Follow the map's review conditions; link the throwaway prototype and record the human's verdict.

## Answer

Use **C’s decision-first layout, A’s expandable Stages control and B’s detailed stage list**. Keep the question, actions and compact sequence of stages in the message. Opening Stages shows the checks, timings and progress without making everyone in the channel scroll past the full card. The choice to expand belongs to each reader and survives compatible live updates.

At approval, C took 22 px more than A on the phone but kept the sequence visible. It saved 144 px compared with B. The detailed list earns its space when someone wants to investigate a stage, not on every post.

Keep the current result visible even when details are collapsed. Distinguish “Updates interrupted” from a confirmed failure and rollback. If another reviewer answers first, explain that the pending answer was not sent. Keep submission, receipt and any private decline separate from the shared result, as in [How does an answer reach the right integration?](08-delivery.md).

This is a recipe for [the component catalogue](12-catalogue.md), not a built-in deployment widget.

### Prototype and observations

[Open the local prototype](http://localhost:15179/harbour-bikes/c/deploys?variant=A). Source: local throwaway branch `prototype/deployment-message`, commit `864f2f48`. From its `crates/moot-web/ui` with moot 0.10.1 on PATH, run `npm ci` once, then `node scripts/prototype-deployment.mjs`. The real demo conversation hosts a simulated deployment. Answers and viewer changes stay in this tab.

Use the arrows to compare layouts without restarting the deployment. The scenario menu starts another run. Try “Bot declines your answer”, approve, then switch from “You” to “Other”. Compare “Updates stop” with “Health check fails”. In “Another viewer answers first”, open the confirmation and wait.

| Layout | Desktop body | Phone body | Trade-off observed at approval |
|---|---:|---:|---|
| A · Inline | 82 px | 138 px | Leaves the most surrounding chat visible. Stage details take another press. |
| B · Stages | 246 px | 304 px | Shows every stage and its result. On the phone, the status and actions wrap onto separate lines below the list. |
| C · Decision | 108 px | 160 px | Leads with the question and shows the sequence in one row. On the phone, actions come before the version and check count. |

Chromium, 1240 × 820 and 390 × 844, both themes: the UX scan found nothing in all 12 approval views. Checked keyboard navigation, confirmation, cancellation, rapid updates while scrolled up, interruption, rollback, another reviewer answering first and private feedback. The measurements and checks cover the three simulated layouts separately, not the combined design or server-side privacy.
