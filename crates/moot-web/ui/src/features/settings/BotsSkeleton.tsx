import { useBoot } from "@/app/boot";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Content } from "./Content";

/** What they are for. */
export const AboutBots = () => (
  <p className="mb-4 text-sm text-pretty text-muted-foreground">A bot is an account for a program. It posts with a token. For {useBoot().workspace.name} only.</p>
);

/** Where the page of the bots comes: its button, and a card with one token. */
export const BotsSkeleton = () => (
  <Content>
    <AboutBots />
    <Loading>
      <Skeleton shape="block" className="h-8 w-26 max-sm:h-11 max-sm:w-30" />
      <div className="mt-4 border border-transparent">
        <span className="flex h-15 items-center gap-3 px-4 max-sm:h-16">
          <Skeleton shape="block" className="size-9 shrink-0" />
          <span className="grid gap-2"><Skeleton className="w-24" /><Skeleton className="w-16" /></span>
        </span>
        <span className="mt-px grid h-14 content-center gap-2 px-4"><Skeleton className="w-24" /><Skeleton className="w-16" /></span>
        <Skeleton shape="block" className="mx-4 mt-2 mb-4 h-7 w-27 max-sm:h-11 max-sm:w-32" />
      </div>
    </Loading>
  </Content>
);
