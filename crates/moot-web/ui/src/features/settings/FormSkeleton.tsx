import { Loading, Skeleton } from "@/components/ui/skeleton";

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
