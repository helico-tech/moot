import { expect, test } from "vitest";
import { initials } from "./avatar";

test("the initials of a name", () => {
  for (const [name, both] of [
    ["Sanne de Vries", "SV"],
    ["Noor el Amrani", "NA"],
    ["Jeroen van Oldenbarnevelt-Hoogendoorn", "JO"],
    ["Aiko Tanaka 田中愛子", "AT"],
    ["Deploys", "DE"],
    ["Lee", "LE"],
    ["émile  zola ", "ÉZ"],
    ["عمر حداد", "عح"],
    ["👩‍🔧 Priya", "👩‍🔧P"],
    ["X", "X"],
    [" ", ""],
  ]) expect(initials(name!), name).toBe(both);
});
