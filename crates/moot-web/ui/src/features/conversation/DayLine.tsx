/** Above the first message of a day. */
export const DayLine = ({ label }: { label: string }) => (
  <div className="px-(--gutter) pt-3 pb-1">
    <div role="separator" aria-label={label} className="flex items-center gap-3 text-xs font-medium text-muted-foreground before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">{label}</div>
  </div>
);
