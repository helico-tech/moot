/** What one can pick. The browser turns it into one of them that is small. */
export const PICTURES = "image/png,image/jpeg,image/gif,image/webp";
/** The most that a picture of somebody is wide, in px: 72 on the screen, and sharp on every one. */
const SIDE = 512;

/** The middle of a picture, as a square, to upload. Fails for what this browser cannot show. */
export async function square(file: Blob): Promise<File> {
  const picture = await createImageBitmap(file), { width, height } = picture;
  const from = Math.min(width, height), side = Math.min(from, SIDE), canvas = Object.assign(document.createElement("canvas"), { width: side, height: side });
  const pen = canvas.getContext("2d")!;
  pen.imageSmoothingQuality = "high";
  pen.drawImage(picture, (width - from) / 2, (height - from) / 2, from, from, 0, 0, side, side);
  picture.close();
  // Safari makes a PNG of it.
  return new Promise((done, fail) => canvas.toBlob((blob) => (blob ? done(new File([blob], `picture.${blob.type.split("/")[1]}`, { type: blob.type })) : fail(new Error("no picture"))), "image/webp", 0.9));
}
