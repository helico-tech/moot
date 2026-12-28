import type { ReactNode } from "react";
import { useBoot } from "@/app/boot";
import { ListSkeleton } from "@/components/ui/list-row";
import { Skeleton } from "@/components/ui/skeleton";
import { Content } from "./Content";

/** What those of this workspace are for. */
export const useAbout = () => `A token lets the command line, a script or an agent act as you. For ${useBoot().workspace.name} only.`;

export const AboutTokens = ({ children }: { children: ReactNode }) => <p className="mb-4 text-sm text-pretty text-muted-foreground">{children}</p>;

/** Where a page of access tokens comes: its button, and the rows. */
export const TokensSkeleton = ({ about }: { about: string }) => (
  <Content>
    <AboutTokens>{about}</AboutTokens>
    <ListSkeleton className="-mx-2"><Skeleton shape="block" className="mx-2 mb-4 h-8 w-29 max-sm:h-11 max-sm:w-34" /></ListSkeleton>
  </Content>
);

/** That of this workspace, until the file of the page has come. */
export const TokensLoading = () => <TokensSkeleton about={useAbout()} />;
