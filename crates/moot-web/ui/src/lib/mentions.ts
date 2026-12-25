import type { PhrasingContent } from "mdast";
import { createContext } from "react";

/** Letters and digits of any script, as the server counts them. */
const LETTER = String.raw`\p{Alphabetic}\p{N}`;
/**
 * `@anna` and `#general` in text that is no code: docs/design/contract.md, section 6, "Mentions in text". The name after an `@` ends in
 * a letter or a digit, so a full stop behind it is not in it.
 */
const TOKEN = new RegExp(String.raw`(?<![${LETTER}_@/.\\-])@([A-Za-z0-9._-]*[A-Za-z0-9])|(?<![${LETTER}_/@#&-])#([${LETTER}][${LETTER}_-]*)`, "gu");

/** A piece of text in which such names are nodes of their own. `components` in `lib/markdown` decides what becomes of them. */
export function split(text: string): PhrasingContent[] {
  const out: PhrasingContent[] = [];
  let at = 0;
  for (const { 0: written, 1: handle, 2: channel = "", index } of text.matchAll(TOKEN)) {
    if (index > at) out.push({ type: "text", value: text.slice(at, index) });
    const [token, name] = handle === undefined ? ["channel", channel] : ["mention", handle];
    // Any node that can stand in a line: `hName` says what it becomes.
    out.push({ type: "emphasis", data: { hName: "span", hProperties: { "data-token": token, "data-name": name.toLowerCase() } }, children: [{ type: "text", value: written }] });
    at = index + written.length;
  }
  if (at < text.length) out.push({ type: "text", value: text.slice(at) });
  return out;
}

/** The names of channels that a text could be about, in small letters. */
export const channelsIn = (text: string) => Array.from(text.matchAll(TOKEN), ([, , name]) => name?.toLowerCase()).filter((name) => name !== undefined);

/** Who and what a name can lead to. */
export type Names = {
  me: number;
  /** Everybody, by handle. */
  people: Map<string, { id: number; name: string; deactivated_at: number | null }>;
  /** The ids of the channels that you may see, by name. */
  channels: Map<string, number>;
  /** Whether `@channel` means everyone here. In a direct message it does not. */
  everyone: boolean;
  /** The address of the conversation. Beside it a person opens. Without it they do not. */
  here?: string;
};
/** Without them every name is text. */
export const NamesContext = createContext<Names | null>(null);
/** The people that the server says a message names. Nothing while it is on its way. */
export const NamedContext = createContext<number[] | undefined>(undefined);
/** Whether Tab stops at the links of a message. It does in the one that has the stop of its list, and wherever there is no list. */
export const StopContext = createContext(true);
