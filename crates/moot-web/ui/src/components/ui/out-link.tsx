import type { ReactNode } from "react";
import { Icon } from "./icon";

/** How to give moot an address with HTTPS. */
export const RUN_IT = "https://github.com/helico-tech/moot#run-it-for-your-team";

/** A link to a page that is not ours. It opens in a new tab, and says so by its icon. */
export const OutLink = ({ href, children }: { href: string; children: ReactNode }) => (
  <a href={href} target="_blank" rel="noopener noreferrer" className="flex min-h-6 items-center gap-1 rounded-sm text-link underline underline-offset-2 max-sm:min-h-11">
    {children}
    <Icon name="external" className="max-sm:size-5" />
  </a>
);
