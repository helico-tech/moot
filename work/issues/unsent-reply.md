# In the channel nothing leads to a reply that was not sent

**Found in** the review of M2 (R2-70). **Pick up with** M3.

A reply that was not sent stands in its thread, and the row of its channel in the sidebar has the warning icon. The error
toast has "Open", which goes to the thread. Once that toast is gone the channel has the mark, and nothing on its page says
which thread it is about. Who has forgotten that has to open the threads one by one.

**Do:** show it at the message that the thread hangs on, for example "Reply not sent." with "Open" where its thread line is, also when it
has no replies yet. Put the text in `docs/design/ui.md`, section 8.
