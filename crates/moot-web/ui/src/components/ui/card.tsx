import type { ReactNode } from "react";

type Props = {
  /** An avatar, before the title. */
  start?: ReactNode;
  title: string;
  /** A `Tag` or two, after the title. */
  tags?: ReactNode;
  /** The second line. */
  text: string;
  /** Buttons, on the right of the title. */
  actions?: ReactNode;
  /** What belongs to it, below a line. */
  children: ReactNode;
};

/** Somebody or something with rows of its own, in a `<ul>` of such cards. */
export const Card = ({ start, title, tags, text, actions, children }: Props) => (
  <li data-slot="card" className="rounded-lg border bg-card text-sm">
    <div className="flex items-center gap-3 px-4 py-3">
      {start}
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <h2 title={title} className="self-baseline truncate font-semibold">{title}</h2>
          {tags}
        </div>
        <p title={text} className="truncate text-xs text-muted-foreground">{text}</p>
      </div>
      {actions && <div className="-mr-2 flex shrink-0 max-sm:-my-1 max-sm:mr-0">{actions}</div>}
    </div>
    <div className="border-t">{children}</div>
  </li>
);
