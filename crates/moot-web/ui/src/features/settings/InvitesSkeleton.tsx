import { ListSkeleton } from "@/components/ui/list-row";
import { Skeleton } from "@/components/ui/skeleton";
import { cn } from "@/lib/utils";
import { Content } from "./Content";

/** Where the page of the invites comes, or that of the people: its button, for the people also the search, and the rows. */
export const InvitesSkeleton = ({ face = false }: { face?: boolean }) => (
  <Content>
    <ListSkeleton start={face ? "face" : undefined} className="-mx-2">
      <Skeleton shape="block" className={cn("mx-2 mb-4 h-8 max-sm:h-11", face ? "w-33 max-sm:w-39" : "w-29 max-sm:w-34")} />
      {face && <Skeleton shape="block" className="mx-2 mb-4 h-8 max-w-100 max-sm:h-11" />}
    </ListSkeleton>
  </Content>
);
