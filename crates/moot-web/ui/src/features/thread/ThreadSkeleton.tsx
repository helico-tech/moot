import { Loading, Skeleton } from "@/components/ui/skeleton";
import { MessageSkeleton } from "@/features/conversation/ConversationSkeleton";

/** Where a thread comes: a message, the divider and its replies. */
export const ThreadSkeleton = () => (
  <Loading className="flex flex-col gap-2.5 px-(--gutter) pt-6.5">
    <MessageSkeleton lines={["w-4/5", "w-2/5"]} />
    <div className="flex h-5.5 items-center max-sm:h-6 max-sm:pt-0.5"><Skeleton className="h-px w-full" /></div>
    {[["w-3/5"], ["w-4/5", "w-1/3"], ["w-1/2"]].map((lines, i) => <MessageSkeleton key={i} lines={lines} />)}
  </Loading>
);
