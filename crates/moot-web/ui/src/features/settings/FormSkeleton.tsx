import { Loading, Skeleton } from "@/components/ui/skeleton";

/** Where a page of settings comes: a field, and above it the heading of its group when it has one. */
export const FormSkeleton = ({ heading = false }: { heading?: boolean }) => (
  <Loading className="max-w-180 px-8 py-6 max-sm:px-(--gutter)">
    {heading && <div className="mb-4 flex h-5 items-center max-sm:h-[22px]"><Skeleton className="w-28" /></div>}
    <div className="mb-1 flex h-4 items-center max-sm:h-[18px]"><Skeleton className="w-12" /></div>
    <Skeleton shape="block" className="h-8 w-72 max-sm:h-11 max-sm:w-full" />
  </Loading>
);
