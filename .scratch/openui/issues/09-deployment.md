# What should a live deployment feel like in a busy channel?

```text
Type: prototype
Label: wayfinder:prototype
Status: claimed
Assignee: Arjan van Wieringen
Blocked by: 04, 05
```

- [What belongs to a message document?](04-document.md)
- [Who can act on a message and see each answer?](05-audience.md)

## Question

Can someone follow a pipeline, approve or cancel it and understand failure without losing their place in surrounding chat? Try rapid ticks, a stalled stage and a second viewer approving first. Can the respondent distinguish [submission, receipt and a private decline](08-delivery.md) from the shared deployment result? Check what the other viewer sees. Compare layouts built from general components, including the ordinary Markdown message beside them. Follow the map's review conditions; link the throwaway prototype and record the human's verdict.

## Review in progress

[Open the local prototype](http://localhost:15179/harbour-bikes/c/deploys?variant=A). Source: local throwaway branch `prototype/deployment-message`, commit `864f2f48`. From its `crates/moot-web/ui` with moot 0.10.1 on PATH, run `npm ci` once, then `node scripts/prototype-deployment.mjs`. The real demo conversation hosts a simulated deployment. Answers and viewer changes stay in this tab.

Use the arrows to compare layouts without restarting the deployment. The scenario menu starts another run. Try “Bot declines your answer”, approve, then switch from “You” to “Other”. Compare “Updates stop” with “Health check fails”. In “Another viewer answers first”, open the confirmation and wait.

| Layout | Desktop body | Phone body | Trade-off observed at approval |
|---|---:|---:|---|
| A · Inline | 82 px | 138 px | Leaves the most surrounding chat visible. Stage details take another press. |
| B · Stages | 246 px | 304 px | Shows every stage and its result. On the phone, the status and actions wrap onto separate lines below the list. |
| C · Decision | 108 px | 160 px | Leads with the question and shows the sequence in one row. On the phone, actions come before the version and check count. |

Chromium, 1240 × 820 and 390 × 844, both themes: the UX scan found nothing in all 12 approval views. Checked keyboard navigation, confirmation, cancellation, rapid updates while scrolled up, interruption, rollback, another reviewer answering first and private feedback. These are observations of the simulation, not a human verdict or a test of server-side privacy.
