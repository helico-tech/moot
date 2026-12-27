import { ApiError, type Schema } from "@/api/client";
import { base } from "@/lib/address";

/** What one can pick. The browser turns it into one of them that is small. */
export const PICTURES = "image/png,image/jpeg,image/gif,image/webp";
/** The most that a picture of somebody is wide, in px: 72 on the screen, and sharp on every one. */
const SIDE = 512;

/** The middle of a picture, as a square. Fails for what this browser cannot show. */
export async function square(file: Blob): Promise<Blob> {
  const picture = await createImageBitmap(file), { width, height } = picture;
  const from = Math.min(width, height), side = Math.min(from, SIDE), canvas = Object.assign(document.createElement("canvas"), { width: side, height: side });
  const pen = canvas.getContext("2d")!;
  pen.imageSmoothingQuality = "high";
  pen.drawImage(picture, (width - from) / 2, (height - from) / 2, from, from, 0, 0, side, side);
  picture.close();
  // Safari makes a PNG of it.
  return new Promise((done, fail) => canvas.toBlob((blob) => (blob ? done(blob) : fail(new Error("no picture"))), "image/webp", 0.9));
}

/** Uploads what `square` made. Gives its id. */
export async function upload(picture: Blob) {
  const url = `${base()}/api/v1/files?name=picture.${picture.type.split("/")[1]}`;
  const res = await fetch(url, { method: "POST", body: picture }).catch(() => { throw new ApiError(0); });
  const body: unknown = await res.json().catch(() => null);
  if (!res.ok || body === null) throw new ApiError(res.status, (body as Schema<"ErrorBody"> | null)?.error);
  return (body as Schema<"File">).id;
}
