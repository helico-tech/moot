import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "./Page";

/** What `/` shows in 0.1.0. M1-01 takes it away, with its row in ui.md, section 8. On a phone it lies below the sidebar, on the same ground. */
export const Start = () => (
  <Page className="max-sm:bg-sidebar">
    <EmptyState as="h1" icon="comment" title="moot is running" text="Channels and sign-in come with the next version." />
  </Page>
);
