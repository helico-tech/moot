import { keep, kept } from "./kept";

/** What one starts with, and what the sheet of a message on a phone offers. */
export const QUICK = ["👍", "❤️", "😂", "🎉", "👀", "✅"];
const MOST = 16;

/** The emoji that somebody used last, newest first. */
export const recent = () => kept("emoji")?.split(" ") ?? QUICK;
export const used = (emoji: string) => keep("emoji", [emoji, ...recent().filter((one) => one !== emoji)].slice(0, MOST).join(" "));
