import { useNavigate } from "react-router";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Card } from "@/features/auth/Card";
import { goTo } from "@/lib/address";
import type { FromNowhere } from "./Entrance";
import { Page } from "./Page";

const title = "This page doesn’t exist", text = "The address may be wrong, or the page has moved.", way = "Go to your messages";

/** For every address in a workspace that is none of ours. `file`: for that of a file, which the server answers with this page when it has none for you. */
export function NotFound({ file = false }: { file?: boolean }) {
  const navigate = useNavigate(), says = file ? "That file is gone" : title;
  return (
    <Page title={says}>
      <EmptyState as="h1" icon="doc" title={says} text={file ? "It was deleted, or you’re not in its conversation." : text} action={<Button onClick={() => navigate("/")}>{way}</Button>} />
    </Page>
  );
}

/** And for every other one on the server. */
export function NoPage() {
  const navigate = useNavigate();
  return <Card title={title} text={text}><Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>{way}</Button></Card>;
}

/** In place of a workspace that is not there for you. The server does not say why. */
export const NoWorkspace = () => (
  <Card title="There’s no workspace here for you" text="The address may be wrong, you were taken out of it, or it was deleted.">
    <Button variant="primary" size="lg" className="w-full" onClick={() => goTo("/", { nowhere: true } satisfies FromNowhere)}>Go to your workspaces</Button>
  </Card>
);
