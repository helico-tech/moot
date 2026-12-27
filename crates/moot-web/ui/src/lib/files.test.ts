import { expect, test } from "vitest";
import { type File, inWords, kindOf, roomFor, rows } from "./files";

const file = (name: string, type: string) => ({ name, type }) as File;

test("only what the server lets a browser show is shown", () => {
  expect(["image/png", "image/webp", "video/webm", "audio/wav"].map((type) => kindOf({ type }))).toEqual(["picture", "picture", "video", "sound"]);
  for (const type of ["image/svg+xml", "image/heic", "text/html", "video/x-matroska", "audio/flac", "application/pdf", "constructor", ""]) expect(kindOf({ type }), type).toBe("card");
});

test("the room of a picture", () => {
  const rooms: [number | null, number | null, number, number, boolean][] = [
    [1600, 900, 400, 225, true],
    [900, 1600, 180, 320, true],
    [400, 320, 400, 320, false],
    [4000, 300, 400, 80, true], // cropped
    [100, 6000, 80, 320, true],
    [200, 100, 200, 100, false],
    [16, 16, 80, 80, false], // as small as it is, in the middle
    [null, null, 400, 320, false],
  ];
  for (const [width, height, wide, high, cover] of rooms) expect(roomFor({ width, height }), `${width} × ${height}`).toEqual({ width: wide, height: high, cover });
});

test("pictures that follow each other are one row, and nothing changes its place", () => {
  const [a, b, c, d] = [file("a", "image/png"), file("b", "image/jpeg"), file("c", "application/pdf"), file("d", "image/png")];
  expect(rows([a!, b!, c!, d!])).toEqual([[a, b], [c], [d]]);
  expect(rows([])).toEqual([]);
});

test("a message without a text is its files", () => {
  expect(inWords({ text: "Look", files: [{ name: "a.png" }] })).toBe("Look");
  expect(inWords({ text: "", files: [{ name: "a.png" }, { name: "b.pdf" }] })).toBe("a.png, b.pdf");
});
