import { crc32, deflateSync } from "node:zlib";
import type { Locator } from "@playwright/test";

/* Files that a test gives to the page, and the two ways in that Playwright has none for: docs/design/testing.md, section 4.2. */

export type Given = { name: string; mimeType: string; buffer: Buffer };

const chunk = (type: string, data: Buffer) => {
  const body = Buffer.concat([Buffer.from(type), data]), size = Buffer.alloc(4), sum = Buffer.alloc(4);
  size.writeUInt32BE(data.length);
  sum.writeUInt32BE(crc32(body));
  return Buffer.concat([size, body, sum]);
};
/** A PNG of this size: hills under a sky. */
export function picture(name: string, width: number, height: number): Given {
  const head = Buffer.alloc(13), rows = Buffer.alloc((width * 3 + 1) * height);
  head.writeUInt32BE(width);
  head.writeUInt32BE(height, 4);
  head.set([8, 2], 8); // 8 bits each of red, green and blue
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const hill = y / height > 0.6 + 0.15 * Math.sin((x / width) * 7), far = y / height > 0.45 + 0.1 * Math.cos((x / width) * 5);
    rows.set(hill ? [47, 122, 91] : far ? [92, 160, 140] : [170, 205, 235], y * (width * 3 + 1) + 1 + x * 3);
  }
  const buffer = Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), chunk("IHDR", head), chunk("IDAT", deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
  return { name, mimeType: "image/png", buffer };
}
/** So many bytes that are nothing. */
export const bytes = (name: string, size: number, mimeType = "application/zip"): Given => ({ name, mimeType, buffer: Buffer.alloc(size, name) });

type Way = "paste" | "dragenter" | "dragover" | "dragleave" | "drop";
/** What the browser tells the page when somebody pastes files, or moves them over it and lets go. */
export const give = (to: Locator, ways: Way[], files: Given[], text = "") => to.evaluate((el, { ways, files, text }) => {
  const data = new DataTransfer();
  for (const { name, type, base64 } of files) data.items.add(new File([Uint8Array.from(atob(base64), (c) => c.charCodeAt(0))], name, { type }));
  if (text) data.setData("text/plain", text);
  const how = { bubbles: true, cancelable: true };
  for (const way of ways) el.dispatchEvent(way === "paste" ? new ClipboardEvent(way, { ...how, clipboardData: data }) : new DragEvent(way, { ...how, dataTransfer: data }));
}, { ways, text, files: files.map(({ name, mimeType: type, buffer }) => ({ name, type, base64: buffer.toString("base64") })) });
