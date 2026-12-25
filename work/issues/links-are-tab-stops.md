# Tab stops at every link in the messages

**Found in** M2-04. **Pick up with** the next story that touches the text of a message.

ui.md, section 6, "Focus": the message list is one stop, and the arrows move inside. The line of a thread keeps to that (`stop` in
`ThreadLine.tsx`): Tab goes to it from its own message only. A link in the text of a message does not: Tab goes through the links of all the
messages above the last one that are on the page before it gets there.

**Do:** give the links in `MessageText` the same `tabIndex`: 0 in the message that is the stop, and -1 in the others. Add a message with a
link above the last one to the test "F6 goes from area to area" in `keyboard.spec.ts`.
