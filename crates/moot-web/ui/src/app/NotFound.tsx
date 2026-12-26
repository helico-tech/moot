import { useNavigate } from "react-router";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Card } from "@/features/auth/Card";
import { Page } from "./Page";

const title = "This page doesn’t exist", text = "The address may be wrong, or the page has moved.", way = "Go to your messages";

/** For every address in a workspace that is none of ours. */
export function NotFound() {
  const navigate = useNavigate();
  return (
    <Page title={title}>
      <EmptyState as="h1" icon="doc" title={title} text={text} action={<Button onClick={() => navigate("/")}>{way}</Button>} />
    </Page>
  );
}

/** And for every other one on the server. */
export function NoPage() {
  const navigate = useNavigate();
  return <Card title={title} text={text}><Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>{way}</Button></Card>;
}
