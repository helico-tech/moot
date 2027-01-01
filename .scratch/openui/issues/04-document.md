# What belongs to a message document?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
```

## Question

Where does a message end and its document begin? Walk through a legacy text post, a file-only reply and a mixed document with repeated, nested components. Which identities and ordering survive replacement, and which belong to attachments, controls or the surrounding conversation? Decide what an old text-only editor may change without discarding richer content. Stay independent of syntax and library.

## Answer

Every message has one shared document: an ordered tree of native components. Replacing the document supplies the whole new tree and its reading order. It does not change the message's identity, author, posting time, channel or DM, thread, position, replies, reactions or attachments.

### Three examples

- **Ordinary post.** `Hello **world**` is shorthand for one Markdown passage. Markdown can also appear between or inside other components. There is no separate rich message type. Keep sending and editing ordinary text simple. We have not launched, so do not design a compatibility layer for old editors. A text edit must never silently discard structure, even if the message changed while the editor was open.
- **File-only reply.** The reply has an empty document. Its attachments belong to the message in the order added. An inline reference shows an attachment in place; unreferenced files appear below the document in their original order. Removing the last reference puts the file back below the body. Explicitly deleting the file removes its inline appearances without removing surrounding content.
- **Deployment.** A Markdown introduction precedes a group with two nested groups, Europe and America, each with a progress indicator and an Approve button. A replacement puts Asia first, moves Europe under another group and omits America. Asia is new, Europe can keep its identity, and America is gone. Neither the repeated labels nor the positions identify the buttons.

A message needs at least one renderable component or an attachment. Progress or a form alone counts. Reject a replacement that would leave neither; it is not a request to delete the message.

### What survives replacement

Authors may give components identities, unique across the whole message. Require an identity for targeted updates, submissions or continuity of local state. Anonymous components have no guarantee of continuity.

- The same identity and kind can continue across moves and changes of parent. Changing kind under the same identity replaces the component and resets its state, as when a progress indicator becomes a summary.
- Removal ends continuity. Reusing an identity later starts a new occurrence. It must not restore old drafts or inherit earlier answers.
- A control's identity is distinct from what it asks. Rewording a label need not change the action. Changing from approving a deployment to approving a rollback must not carry over an answer or draft. A submission stays tied to what the person actually answered.

Expanded sections, focus and unfinished input are local presentation, not shared content. An ordinary progress tick must not erase a compatible draft. Replacing the document never submits a draft or publishes a private answer.
