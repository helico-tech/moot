import { NO_ANSWER, whyNone } from "@/api/failed";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";

/** In place of all that a sign-in gives, when the server did not say what that is. */
export const CantBoot = ({ why, again }: { why: unknown; again: () => void }) => (
  <EmptyState
    as="h1"
    icon="warning"
    title="Can’t load your messages"
    text={whyNone(why, NO_ANSWER)}
    // The button goes, and the focus would go with it.
    action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
  />
);
