# A late answer reaches a dialog that was closed and opened again

**Found in** the review of the fix for "New channel" (R5-32), by reading the code; nobody has seen it happen. **Pick up with** M3.

Close "Add people" or "Invite people" while the server is still answering, and open it again: the answer of the first time
then comes into the dialog that is open now. "Add people" closes, or puts back who was picked the first time. "Invite
people" goes on to the link that was made the first time.

**Do:** the same as `ChannelForm.tsx` does with `useStill` (`lib/still.ts`): an answer counts only while the dialog that asked for it is open.
