import { useQueryClient } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { ACCOUNT, type Mine } from "@/app/account";
import { useBoot } from "@/app/boot";

/** What every page of settings is in. */
export const Content = ({ children }: { children: ReactNode }) => <div className="max-w-180 px-8 py-6 max-sm:px-(--gutter)">{children}</div>;

/** At the top of a page that is about one workspace, for who is in more than one. */
export function OnlyHere() {
  const { workspace } = useBoot(), mine = useQueryClient().getQueryData<Mine>(ACCOUNT);
  return mine && mine.workspaces.items.length > 1 && <p className="mb-6 text-sm wrap-anywhere text-muted-foreground">For {workspace.name} only.</p>;
}
