import { expect, test } from "vitest";
import { cn } from "./utils";

test("of two classes that clash the last wins", () => {
  expect(cn("h-8 px-3", false, "px-2")).toBe("h-8 px-2");
  expect(cn("text-sm", "text-title")).toBe("text-title");
  expect(cn("text-faint", "text-destructive")).toBe("text-destructive");
});

test.each(["text-tag", "text-code", "text-title", "text-hero"])("%s is a size: a colour leaves it alone", (size) => {
  expect(cn(size, "text-muted-foreground")).toBe(`${size} text-muted-foreground`);
});
