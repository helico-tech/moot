import { expect, test } from "vitest";
import { addressFrom, handleFrom } from "./handle";

test.each([
  ["Sanne de Vries", "sanne-de-vries"],
  ["  Fleur  Daniëls ", "fleur-daniels"],
  ["Sam O'Neill", "sam-oneill"],
  ["Aiko Tanaka 田中愛子", "aiko-tanaka"],
  ["2 Fast", "fast"],
  ["Lee.", "lee"],
  ["Daan B. Okafor", "daan-b-okafor"],
  ["Øyvind Ødegård", "oyvind-odegard"],
  ["Łukasz Weiß", "lukasz-weiss"],
  ["Æsa Þórðardóttir", "aesa-thordardottir"],
  ["عمر حداد", ""],
  ["", ""],
  [`${"a".repeat(31)} b`, "a".repeat(31)],
])("%s is @%s", (name, handle) => {
  expect(handleFrom(name)).toBe(handle);
});

test.each([["Stroopwafel Software", "stroopwafel-software"], ["St. Mary's & Co", "st-marys-co"], ["田中", ""]])("the workspace %s is at /%s", (name, address) => expect(addressFrom(name)).toBe(address));
