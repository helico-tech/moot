# Can an interactive report stay readable and keep drafts private?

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

Try a chart with a table alternative, local filtering and a form with choices, a date and free text. What should two readers see when one filters, starts a draft or submits while the data changes? Check narrow layouts, focus, errors and accessible labels. Follow the map's review conditions; link the throwaway prototype and record the human's verdict.

## Answer

Use **C’s short summary and visible action**. Put **A’s labelled chart** inside expandable details, with **B’s table** as an alternative. Both views and the summary use the same filtered figures. The extra press to see the distribution keeps the original request in view. On the phone, C took 122 px before expansion, compared with 677 px for A.

Open **B’s private form in a dialog or phone sheet**. Repeat the relevant live summary there because the sheet covers the figures. Say who receives the answer and what they intend to share. Focus the first invalid field on error. After submission, focus the private receipt and distinguish submission from confirmation of a shift.

The bookings change for everyone. Each reader controls their own filter, chart or table view and expanded details. A compatible update keeps the draft and keyboard focus. Closing the form leaves the draft available to resume. [Who can act on a message and see each answer?](05-audience.md) governs draft removal and submission visibility. Another reader sees neither the draft nor the receipt. Only a separate update from the author publishes results.

This is a way to combine [native components](12-catalogue.md), not a special report type. The review approved the combination; the checks below cover the three layouts separately.

### Prototype and observations

[Open the workshop report](http://localhost:15181/harbour-bikes/c/workshop?variant=B). Source: local throwaway branch `prototype/workshop-report`, commit `81b25597`. From its `crates/moot-web/ui` with moot 0.10.1 on PATH, run `npm ci` once, then `node scripts/prototype-report.mjs`. The report simulates two readers in one tab. The surrounding demo stays signed in as Mia. Use made-up notes: this tab keeps both readers’ state across reloads. Scene → Reset both readers clears it.

Workshop Bot reports the week’s bookings and asks for help. Start live updates under Scene. Filter to Repairs, switch between the chart and table, then offer a shift. Try sending without a date. Choose a day and shift and start a note. Close the sheet if open. Use the eye beside Mia to read as Tom. Start a different note, then return to Mia, reload and send. Compare Tom’s view with Mia’s receipt.

| Layout | Desktop body | Phone body | Trade-off before answering |
|---|---:|---:|---|
| A · Inline | 501 px | 677 px | The labelled bars and form are together. At the end of the phone conversation the author and title have already scrolled out of view. |
| B · Table | 297 px | 359 px | Exact dates and counts fit below the original request. The private form opens separately and repeats the live summary, but covers the daily figures on a phone. |
| C · Brief | 84 px | 122 px | The busiest day and offer are visible among ordinary messages. Seeing the distribution takes another press. Opening both sections uses 738 px on the phone. |

Chromium at 1240 × 820 and 390 × 844: no UX scan findings in the 12 initial views across both themes, or in six additional views of the sheet, errors and expanded brief. Checked the visible labels, table headers and control names in the accessibility tree. The filtered chart, table and total agreed. Keyboard input stayed focused while bookings changed. Submitting with missing fields focused the date. A valid submission moved focus to a private receipt, not a shift confirmation.

Across all three layouts, the other reader kept a separate filter and draft. Reloading restored each draft, discard cleared it, and one reader’s submission did not change the other’s form. Also exercised the sheet and receipt at 320 × 640: controls wrapped, and a tie in the summary could add a line, but the focused note stayed in place. These checks cover simulated views, not server permissions, delivery or a real screen reader.
