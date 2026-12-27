import { useBoot } from "@/app/boot";
import { ListSkeleton } from "@/components/ui/list-row";
import { Skeleton } from "@/components/ui/skeleton";
import { Content } from "./Content";

/** What they are for. */
export const AboutTokens = () => (
  <p className="mb-4 text-sm text-pretty text-muted-foreground">A token lets the CLI, a script or an agent act as you. For {useBoot().workspace.name} only.</p>
);

/** Where the page of the access tokens comes: its button, and the rows. */
export const TokensSkeleton = () => (
  <Content>
    <AboutTokens />
    <ListSkeleton className="-mx-2"><Skeleton shape="block" className="mx-2 mb-4 h-8 w-29 max-sm:h-11 max-sm:w-34" /></ListSkeleton>
  </Content>
);
