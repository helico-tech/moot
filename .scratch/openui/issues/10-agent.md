# How should a working agent share progress and ask for help?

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

Try a thread reply that streams Markdown, revises a checklist, adds code and pauses for a decision. Can readers tell what needs them, keep reading older content and answer by keyboard while output changes? Compare an interrupted answer with a finished one. Follow the map's review conditions; link the throwaway prototype and record the human's verdict.

## Review in progress

[Open the local prototype](http://localhost:15180/harbour-bikes/c/general?variant=C). Source: local throwaway branch `prototype/agent-reply`, commit `d10cf473`. From its `crates/moot-web/ui` with moot 0.10.1 on PATH, run `npm ci` once, then `node scripts/prototype-agent.mjs`. The agent and its answers are simulated in one tab. No prices are changed.

Site helper investigates a price mismatch in a thread. Replay streams Markdown, adds a code block and asks when the offer ends. The checks continue while the buttons are available. Switch layouts with the arrows without restarting the reply. Try Scene → Interrupted after 4 checks, then Resume this attempt. Compare with Finished with a draft.

| Layout | Desktop body | Phone body | Trade-off observed while waiting for an answer |
|---|---:|---:|---|
| A · Journal | 440 px | 476 px | The explanation reads in order. The checklist and code separate the finding from the question. |
| B · Tasks | 485 px | 521 px | Each step has its evidence beside it. On the phone, only the end of the original request fits above the reply. |
| C · Summary | 238 px | 302 px | The finding and question stay together. The original request and earlier replies remain visible. Inspecting the code takes another press. |

Chromium, 1240 × 820 and 390 × 844, both themes: the UX scan found nothing in all 12 waiting views. With older replies in view, the thread held its position through streaming and the question appearing. In each layout, keyboard focus stayed on an answer as the check count changed, then moved to the private receipt on submission. Interruption kept the partial output but removed the answer buttons. Resuming kept the expanded details open. Both choices led to the corresponding draft, not a published change.
