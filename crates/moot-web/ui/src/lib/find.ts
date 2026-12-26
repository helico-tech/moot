import { Combobox } from "@base-ui/react/combobox";

/** Whether a text has what was typed, or starts with it. Capitals and accents do not count. */
export function useFinder() {
  const { contains, startsWith } = Combobox.useFilter({ sensitivity: "base" });
  // It does not see punctuation either: with nothing else in it, "?" would be in every text.
  const plain = (typed: string) => !/[^\p{P}\s]/u.test(typed);
  return {
    contains: (text: string, typed: string) => (plain(typed) ? text.includes(typed) : contains(text, typed)),
    startsWith: (text: string, typed: string) => (plain(typed) ? text.startsWith(typed) : startsWith(text, typed)),
  };
}
