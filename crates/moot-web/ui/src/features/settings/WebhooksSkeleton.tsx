import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Content } from "./Content";

/** What the two kinds are. */
export const AboutWebhooks = () => (
  <p className="mb-4 text-sm text-pretty text-muted-foreground">With an incoming webhook another tool posts into a channel. With an outgoing one moot sends what happens in public channels to an address.</p>
);

/** The button, the first heading and a row. Leave one small line below the channel for delivery details. */
export const WebhooksSkeleton = () => (
  <Content>
    <AboutWebhooks />
    <Loading>
      <Skeleton shape="block" className="h-8 w-35 max-sm:h-11 max-sm:w-42" />
      <span className="mt-6 mb-2 flex h-lh items-center text-sm"><Skeleton className="w-17" /></span>
      <span className="flex items-center gap-3 py-2">
        <Skeleton shape="block" className="size-9 shrink-0" />
        <span className="pb-[1lh] text-xs">
          <span className="flex h-lh items-center text-sm"><Skeleton className="w-24" /></span>
          <span className="flex h-lh items-center"><Skeleton className="w-16" /></span>
        </span>
      </span>
    </Loading>
  </Content>
);
