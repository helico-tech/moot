import { expect, test } from "vitest";
import { initials } from "./avatar";

test("the initials of a name", () => {
  for (const [name, both] of [
    ["Mia Larsen", "ML"],
    ["Noor de Vries", "NV"],
    ["Maximiliane von Hohenberg-Lichtenstein", "MH"],
    ["Aiko Tanaka 田中愛子", "AT"],
    ["Workshop bot", "WB"],
    ["Lee", "LE"],
    ["émile  zola ", "ÉZ"],
    ["عمر حداد", "عح"],
    ["👩‍🔧 Priya", "👩‍🔧P"],
    ["X", "X"],
    [" ", ""],
  ]) expect(initials(name!), name).toBe(both);
});
