import type { Schema } from "@/api/client";
import { base } from "./address";

/* What a file is to a reader: ui.md, section 6, "Files". */

export type File = Schema<"File">;

/** What the server lets a browser show in its place, by what is in it and not by what somebody says it is (contract.md, section 7). All else is a card: `image/svg+xml` too, for a script can be in it. */
const SHOWN: Record<string, "picture" | "video" | "sound"> = {
  "image/png": "picture", "image/jpeg": "picture", "image/gif": "picture", "image/webp": "picture", "image/avif": "picture",
  "video/mp4": "video", "video/quicktime": "video", "video/webm": "video",
  "audio/mp4": "sound", "audio/mpeg": "sound", "audio/ogg": "sound", "audio/wav": "sound",
};
export const kindOf = ({ type }: Pick<File, "type">) => (Object.hasOwn(SHOWN, type) ? SHOWN[type]! : "card");

/** Where its bytes are. */
export const addressOf = ({ url }: Pick<File, "url">) => base() + url;

/** Saves it, under its own name. */
export function download(file: File) {
  const link = document.createElement("a");
  link.href = addressOf(file);
  link.download = file.name;
  link.click();
}

const WIDE = 400, HIGH = 320, LEAST = 80; // px

/** The room of a picture that stands alone, before it is there. `cover`: it fills that room, and is cropped when it is very wide or very tall. A small one is never made larger. */
export function roomFor({ width, height }: Pick<File, "width" | "height">) {
  if (!width || !height) return { width: WIDE, height: HIGH, cover: false };
  const scale = Math.min(1, WIDE / width, HIGH / height), side = (px: number) => Math.max(LEAST, Math.round(px * scale));
  return { width: side(width), height: side(height), cover: scale < 1 };
}

/** The files in their order, with pictures that follow each other in one row. */
export function rows(files: File[]) {
  const all: File[][] = [];
  for (const file of files) {
    const last = all.at(-1);
    if (last && kindOf(file) === "picture" && kindOf(last[0]!) === "picture") last.push(file);
    else all.push([file]);
  }
  return all;
}

/** Its text, or the names of its files when it has none. */
export const inWords = ({ text, files }: { text: string; files: Pick<File, "name">[] }) => text || files.map(({ name }) => name).join(", ");
