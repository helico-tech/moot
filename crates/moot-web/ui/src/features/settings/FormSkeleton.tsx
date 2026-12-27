import { Loading, Skeleton } from "@/components/ui/skeleton";
import { cn } from "@/lib/utils";
import { OnlyHere } from "./Content";

/** Where a page of settings comes: a field, or the picture and the two fields of a person. */
export const FormSkeleton = ({ picture = false }: { picture?: boolean }) => (
  <Loading className="grid gap-4 px-8 py-6 max-sm:px-(--gutter)">
    {picture && <Skeleton shape="circle" className="size-18" />}
    {(picture ? ["name", "status"] : ["one"]).map((field) => (
      <div key={field}>
        <div className="mb-1 flex h-4 items-center max-sm:h-[18px]"><Skeleton className="w-12" /></div>
        <Skeleton shape="block" className="h-8 w-100 max-w-full max-sm:h-11" />
      </div>
    ))}
  </Loading>
);

/** Where the notifications come: a switch, and one of three. */
export const NotificationsSkeleton = () => (
  <Loading className="px-8 py-6 max-sm:px-(--gutter)">
    <OnlyHere />
    {[1, 3].map((rows) => (
      <div key={rows} className={rows > 1 ? "mt-8 pt-6.25" : undefined}>
        <div className={cn("mb-3 flex h-5 items-center max-sm:h-5.5", rows > 1 && "max-sm:mb-1")}><Skeleton className="w-24" /></div>
        <div className="flex flex-col gap-1 max-sm:gap-0">
          {Array.from({ length: rows }, (_, row) => <div key={row} className="flex h-6 items-center max-sm:h-11"><Skeleton className="w-60" /></div>)}
        </div>
      </div>
    ))}
  </Loading>
);
