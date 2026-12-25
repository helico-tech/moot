import type { ReactNode } from "react";

/** What every page of settings is in. */
export const Content = ({ children }: { children: ReactNode }) => <div className="max-w-180 px-8 py-6 max-sm:px-(--gutter)">{children}</div>;
