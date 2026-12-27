import { useLayoutEffect, useRef } from "react";
import { cn } from "@/lib/utils";
import type { IconName } from "./icon";

/** What a file is, at a glance. */
export const iconOf = (type: string): IconName => (type.startsWith("image/") ? "image" : /^(video|audio)\//.test(type) ? "play" : "doc");

/** Makes a text that is cut as wide as what shows of it: the browser leaves the room of the letters that it takes away, and then the ending looks like another word. */
function fit(start: HTMLElement) {
  start.style.maxWidth = "";
  const text = start.firstChild, room = start.getBoundingClientRect().width;
  if (!text || start.scrollWidth <= start.clientWidth) return;
  const range = document.createRange(), wide = (letters: number) => { range.setStart(text, 0); range.setEnd(text, letters); return range.getBoundingClientRect().width; };
  const pen = document.createElement("canvas").getContext("2d")!;
  pen.font = getComputedStyle(start).font;
  const dots = pen.measureText("…").width, all = text.textContent ?? "";
  let from = 1, to = all.length; // the first letter always shows
  while (from < to) { const half = Math.ceil((from + to) / 2); if (wide(half) + dots <= room) from = half; else to = half - 1; }
  start.style.maxWidth = `${Math.ceil(wide(all.slice(0, from).trimEnd().length) + dots)}px`;
}

type Props = {
  name: string;
  /** In the middle of its place. */
  centered?: boolean;
};

/** The name of a file on one line, as wide as its place. A long one that does not fit is cut before its ending. */
export function FileName({ name, centered = false }: Props) {
  const start = useRef<HTMLSpanElement>(null);
  const dot = name.lastIndexOf("."), end = name.length > 16 && dot > 0 && name.length - dot <= 10 ? dot : name.length; // a short one stays whole, for who hears it
  useLayoutEffect(() => {
    const el = start.current!, look = new ResizeObserver(() => fit(el));
    look.observe(el.parentElement!); // not what it changes itself
    return () => look.disconnect();
  }, [name]);
  return <span dir="auto" title={name} className={cn("flex w-full min-w-0 font-medium whitespace-pre", centered && "justify-center")}><span ref={start} className="truncate">{name.slice(0, end)}</span>{name.slice(end)}</span>;
}
