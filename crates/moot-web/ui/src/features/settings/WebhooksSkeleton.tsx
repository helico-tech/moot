import { ListSkeleton } from "@/components/ui/list-row";
import { Skeleton } from "@/components/ui/skeleton";
import { Content } from "./Content";

/** What the two kinds are. */
export const AboutWebhooks = () => (
  <p className="mb-4 text-sm text-pretty text-muted-foreground">With an incoming webhook another tool posts into a channel. With an outgoing one moot sends what happens in public channels to an address.</p>
);

/** Where the page of the webhooks comes: its button, the heading of the first group, and a row. */
export const WebhooksSkeleton = () => (
  <Content>
    <AboutWebhooks />
    <ListSkeleton rows={1} start="face" className="-mx-2">
      <Skeleton shape="block" className="mx-2 h-8 w-35 max-sm:h-11 max-sm:w-42" />
      <span className="mx-2 mt-6 mb-2 flex h-5 items-center"><Skeleton className="w-17" /></span>
    </ListSkeleton>
  </Content>
);
