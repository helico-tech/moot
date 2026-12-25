import { Loading, Skeleton } from "@/components/ui/skeleton";
import { cn } from "@/lib/utils";

/** How wide the lines of text of each message are. */
const MESSAGES = [["w-3/5"], ["w-4/5", "w-2/5"], ["w-1/2"], ["w-2/3"], ["w-3/4", "w-1/3"], ["w-2/5"]];

export const MessageSkeleton = ({ lines }: { lines: string[] }) => (
  <div className="flex gap-3">
    <Skeleton shape="circle" className="mt-0.5 size-9 shrink-0" />
    <div className="max-w-170 flex-1">
      <div className="flex h-5 items-center max-sm:h-[22px]"><Skeleton className="w-24" /></div>
      {lines.map((width) => <div key={width} className="flex h-[22px] items-center max-sm:h-6"><Skeleton className={cn(width)} /></div>)}
    </div>
  </div>
);

/** Where the messages of a conversation come: the newest ones are at the bottom. */
export const ConversationSkeleton = () => (
  <Loading className="flex min-h-full flex-col justify-end gap-2.5 px-(--gutter) pt-4 pb-4.5">
    {MESSAGES.map((lines, i) => <MessageSkeleton key={i} lines={lines} />)}
  </Loading>
);
