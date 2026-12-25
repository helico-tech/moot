import { ListSkeleton } from "@/components/ui/list-row";
import { Skeleton } from "@/components/ui/skeleton";
import { Content } from "./Content";

/** Where the page of the invites comes: its button, and the rows. */
export const InvitesSkeleton = () => (
  <Content>
    <ListSkeleton face={false} className="-mx-2"><Skeleton shape="block" className="mx-2 mb-4 h-8 w-29 max-sm:h-11 max-sm:w-34" /></ListSkeleton>
  </Content>
);
