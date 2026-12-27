import type { ReactNode } from "react";

/** A link in the middle of a sentence, to a page that the browser loads. On a phone a press next to it counts too. */
export const TextLink = ({ href, children }: { href: string; children: ReactNode }) => (
  <a href={href} className="relative rounded-sm text-link underline underline-offset-2 before:absolute before:inset-x-0 before:-inset-y-1 max-sm:before:-inset-y-3">{children}</a>
);
