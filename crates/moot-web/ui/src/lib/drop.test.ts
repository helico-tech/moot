import { expect, test } from "vitest";
import { pastesFiles } from "./drop";

test("what is pasted is files, and not the picture that Office puts beside a text", () => {
  const paste = (text: string, ...names: string[]) => pastesFiles({ files: names.map((name) => ({ name })), getData: () => text } as unknown as DataTransfer);
  expect(paste("", "image.png")).toBe(true); // a picture of the screen, or one from a page
  expect(paste("plan.pdf", "plan.pdf")).toBe(true); // the Finder
  expect(paste("/home/sanne/a.txt\n/home/sanne/b.txt", "a.txt", "b.txt")).toBe(true);
  expect(paste("Rack\t15 kg", "image.png")).toBe(false);
  expect(paste("hello")).toBe(false);
});
