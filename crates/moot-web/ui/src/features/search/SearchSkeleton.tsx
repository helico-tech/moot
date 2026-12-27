import { Loading, Skeleton } from "@/components/ui/skeleton";
import { Content } from "@/features/settings/Content";

/** Where the results come: four, of the height that they have. */
export const ResultsSkeleton = ({ rows = 4 }: { rows?: number }) => (
  <Loading className="-mx-2">
    {["w-80", "w-60", "w-100", "w-72"].slice(0, rows).map((width) => (
      <span key={width} className="block px-2 py-3">
        <span className="flex h-5 items-center gap-1"><Skeleton shape="block" className="mx-0.5 size-4" /><Skeleton className="w-16" /></span>
        <span className="mt-1 flex gap-3">
          <Skeleton shape="circle" className="mt-0.5 size-9 shrink-0" />
          <span className="grid min-w-0 flex-1 grid-cols-1 content-start *:my-1.25"><Skeleton className="w-32" /><Skeleton className={`${width} max-w-full`} /></span>
        </span>
      </span>
    ))}
  </Loading>
);

/** Where the page comes: its field, its filters and the results. */
export const SearchSkeleton = () => (
  <Content>
    <Loading>
      <Skeleton shape="block" className="h-8 max-sm:h-11" />
      <span className="mt-2 flex flex-wrap gap-2">{["w-33", "w-29", "w-33"].map((width, i) => <Skeleton key={i} shape="block" className={`h-8 max-sm:h-11 ${width}`} />)}</span>
    </Loading>
  </Content>
);
