import { useNavigate } from "react-router";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "./Page";

/** For every address that is none of ours. */
export function NotFound() {
  const navigate = useNavigate(), title = "This page doesn’t exist";
  return (
    <Page title={title}>
      <EmptyState as="h1" icon="doc" title={title} text="The address may be wrong, or the page has moved." action={<Button onClick={() => navigate("/")}>Go to your messages</Button>} />
    </Page>
  );
}
