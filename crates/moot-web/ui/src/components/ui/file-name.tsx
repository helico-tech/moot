import type { IconName } from "./icon";

/** What a file is, at a glance. */
export const iconOf = (type: string): IconName => (type.startsWith("image/") ? "image" : /^(video|audio)\//.test(type) ? "play" : "doc");

/** The name of a file on one line. A long one that does not fit is cut before its ending. */
export function FileName({ name }: { name: string }) {
  const dot = name.lastIndexOf("."), end = name.length > 16 && dot > 0 && name.length - dot <= 10 ? dot : name.length; // a short one stays whole, for who hears it
  return <span dir="auto" title={name} className="flex max-w-full min-w-0 font-medium whitespace-pre"><span className="truncate">{name.slice(0, end)}</span>{name.slice(end)}</span>;
}
