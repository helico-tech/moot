import { useEffect, useState } from "react";
import { Ask } from "@/features/channels/Ask";
import { guard, letGo } from "@/lib/unsaved";

/** On a page with something to save, `when` that has changed: it asks before one leaves, whatever way. */
export function Unsaved({ when }: { when: boolean }) {
  const [leave, setLeave] = useState<() => void>(), [open, setOpen] = useState(false);
  useEffect(() => (when ? guard((leave) => { setLeave(() => leave); setOpen(true); }) : undefined), [when]);
  return (
    <Ask
      title="Leave without saving?"
      text="What you changed here is lost."
      verb="Leave"
      no="Stay"
      open={open}
      onClose={() => setOpen(false)}
      onYes={async () => { letGo(); leave?.(); }}
    />
  );
}
