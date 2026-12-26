# In a toast on a phone, "Open" lies on "Close"

**Found in** M2.5-06, by the UX scan. **Pick up with** the next story that touches `components/ui/toast.tsx`.

When a message was not sent and you have gone to another conversation, a toast says "Message not sent in #general." with "Open". On a phone
the place to press "Open" and that of "Close" lie over each other for 8 px. No screen in the catalogue shows this toast on a phone, so
`just shots` does not find it. It came up only while the toast was shown by mistake in the conversation itself.

**Do:** leave room between the two.

**Test:** a screen in the catalogue with this toast, on a phone; the UX scan says nothing found.
