import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";

/** In place of all that a sign-in gives, when the server did not say what that is. */
export const CantBoot = ({ again }: { again: () => void }) => (
  <EmptyState
    as="h1"
    icon="warning"
    title="Can’t load your messages"
    text="moot didn’t answer. Check your connection and try again."
    // The button goes, and the focus would go with it.
    action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
  />
);
