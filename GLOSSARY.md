# Moot conversations

People and bots talk in channels, direct messages and threads. These terms distinguish what they post from what changes as work progresses.

## Language

**Message**:
One post by one author. It keeps its identity, replies and reactions when its content changes.

**Message document**:
The shared body of a **Message**, made of **Message components** in reading order. An ordinary post has one Markdown passage; a file-only reply has an empty body.

**Message component**:
A part of a **Message document**, such as a Markdown passage, a progress indicator or a control. Some components contain others.

**Document draft**:
A **Message document** its author has not published, kept on their own device. It can be temporarily invalid. An unfinished answer to a **Message question** is not one.

**Message text**:
The shared words of a **Message document** in reading order, for places that cannot show its components. It never includes a **Submission** or **Local presentation**.

**Component catalogue**:
The kinds of **Message component** moot understands and the rules for combining them in a **Message document**.

**Document format version**:
An identifier for the rules used to read and write a **Message document**. A new **Document revision** need not change its format version.

**Catalogue revision**:
An identifier for a particular edition of the **Component catalogue**. It tells an author whether the catalogue they have is still current.

**Component occurrence**:
One uninterrupted appearance of an identified **Message component**. Moving it preserves the occurrence; removing it and later reusing its identity starts another.

**Attachment**:
A file that belongs to a **Message**, whether or not its **Message document** shows the file inline.

**Local presentation**:
How one reader has a **Message document** open, including expanded sections, filters, focus and unfinished answers.

**Live message**:
A **Message** whose author says when posting it that its content can change as work progresses. Updates can be interrupted, resumed or finished.

**Live run**:
One stretch during which a **Live message** accepts **Live updates**, from posting or resumption until interruption or finish. Resuming starts a new run.

**Live update**:
A change to a **Message document** that reflects ongoing work, such as a build finishing a step. It is not a **Correction** or another post.

**Correction**:
A change the author marks as an edit to what they posted, even in a **Live message**.

**Document revision**:
One version of a particular **Message document**. A **Correction** or **Live update** changes the revision; a reaction or reply does not.

**Message question**:
One request for an answer in a **Message document**. Several controls can offer answers to the same question, such as Approve and Cancel.

**Question context**:
A read-only part of the same **Message document** shown alongside a **Message question** to help the reader answer. It is not part of the **Submission**.

**Question attempt**:
One opening of a **Message question** for answers. Reopening the same question starts a new attempt.

**Submission**:
An answer a person or bot sends during a **Question attempt**. Choosing Approve submits an answer; it does not grant permission to deploy.

**Respondent**:
The person or bot whose answer a **Submission** records.

**Submission revision**:
One version of a **Submission**, including a change of answer or a withdrawal. It is independent of the **Document revision**.

**Submission acknowledgement**:
The message author's confirmation that they received a particular **Submission revision**. It does not mean they accepted the answer or acted on it.

**Submission outcome**:
The message author's report that they accepted, declined or failed to process a particular **Submission revision**.
