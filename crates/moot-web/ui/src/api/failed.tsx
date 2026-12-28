import type { ReactNode } from "react";
import { RequestNumber } from "@/components/ui/request-number";
import { toast } from "@/components/ui/toast";
import { numberOf, words } from "./client";

/* What a person reads when something went wrong: ui.md, section 8, "A number to pass on". */

/** On a page, in a dialog or below a field. */
export function said(error: unknown): ReactNode {
  const number = numberOf(error);
  return number ? <>{words(error)}<RequestNumber number={number} /></> : words(error);
}

/** The same in a toast. */
export const sorry = (error: unknown) => toast(words(error), { kind: "error", number: numberOf(error) });

/** For a page that shows nothing without the server. */
export const NO_ANSWER = "moot didn’t answer. Check your connection and try again.";

/** Why there is nothing to show. With a number the server did answer, so it is not the connection. */
export const whyNone = (error: unknown, otherwise = "Check your connection and try again.") => (numberOf(error) ? said(error) : otherwise);
