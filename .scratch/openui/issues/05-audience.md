# Who can act on a message and see each answer?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
```

## Question

For an approval, a poll and a private form draft, distinguish what belongs to the channel, the respondent, the integration and the current device. Who may submit, read, revise, withdraw or publish a result? What happens on a membership change, deletion or a second approval? Separate permission to answer in moot from permission to perform an external deployment.

## Answer

Everyone who can read the message can see the question. Only the respondent and the message author can read the submission in moot. The author, a person or bot, is the sole recipient. A question cannot name a different recipient or forward answers to a third party.

### Who can answer

Use the same checks as for a reaction: an active member of the conversation, an open channel and a message that has not been deleted. This applies in DMs and threads too. Someone browsing a public channel must join first. The author can further restrict an action to a list of workspace users. Moot checks eligibility when accepting the answer, not just when showing the control.

People and bots can answer through the web, HTTP, CLI and MCP. A workspace token needs `write` or higher. Moot records the authenticated workspace user, not proof that a person clicked. A deployment service must check production access for itself. “Answer submitted”, “Approval accepted by Deploy Bot” and “Deployment complete” are three different facts.

### Who sees what

- **Current device.** Keep unfinished form values locally across reloads and compatible live updates. Never send them to moot or the integration. Clear them on successful submission, discard, loss of access, message deletion or an incompatible change to the question.
- **Respondent and author.** Before submission, show who receives the answer and what they intend to share. For example: “Planning Bot receives your vote and will post only totals.” A vote is not anonymous to Planning Bot. Neither channel membership nor admin rights grant access to other people's answers.
- **Conversation.** Moot shows only changes needed to explain availability, such as a question closing. It does not announce who answered or what they chose. Private answers stay out of shared documents, channel events and general outgoing webhooks. The author publishes results separately by updating the document. Moot cannot prevent a recipient from sharing information it has received.

### Three submission rules

The rule belongs to the [message question](../../../GLOSSARY.md), not each button. The author can explicitly allow respondents to revise or withdraw their own answers while the question is open. Otherwise answers are final. A withdrawal tells the recipient; it cannot reverse an external action.

| Rule | Example | What moot enforces |
|---|---|---|
| Once | Approve or Cancel a deployment | Both buttons answer one question. The first accepted submission closes it for everyone, even if the integration is offline. Two simultaneous answers cannot both win. |
| Once per respondent | Offsite poll | Each respondent sees their own current vote. A permitted revision replaces it; withdrawal leaves no current vote. The integration counts votes and publishes any totals. |
| Repeatable | Instructions for an agent | Each new submission is a separate answer. |

If Deploy Bot rejects Mia's approval, the question stays closed until the author explicitly reopens it. This starts a new attempt at the same question. Keep the prior submission and outcome. Someone else can now approve, but a delayed click from the previous attempt cannot count. Moot handles submission rules and delivery, not approval workflows.

### What changes over time

- **Question changes.** Moving controls, cosmetic wording and unrelated updates preserve the question. Changing its meaning, choices, publication terms or submission rules starts a new question. Earlier submissions stay tied to the original terms. A different recipient requires a different author and therefore a new message. Eligibility changes apply only to future actions.
- **Respondent leaves or is deactivated.** No new answers, revisions or withdrawals. Losing access to the conversation also ends access to its submission history. An accepted answer stands; the integration decides whether it still counts.
- **Author leaves or is deactivated.** Stop accepting answers and explain that the recipient is unavailable. The author cannot retrieve answers while lacking access. Returning does not reactivate outstanding questions; the author must explicitly reopen them.
- **Control removed.** Close its question without erasing submissions. Reusing the control identity later does not restore answers or drafts, as in [What belongs to a message document?](04-document.md).
- **Message deleted.** Close all controls, delete the submissions from moot and prevent retrieval or replay, even if a thread placeholder remains. Replies follow normal deletion rules. Moot cannot recall copies already delivered to an integration.

[How does an answer reach the right integration?](08-delivery.md) covers delivery, retention and distinguishing programs acting as the same author.
