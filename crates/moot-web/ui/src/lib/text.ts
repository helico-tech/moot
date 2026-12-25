/** The text of a message as the server takes it (contract.md, section 1, "Block"): that is what it shows, and what its length is of. */
export function block(text: string) {
  const shown = text.replace(/\r\n?/g, "\n").replace(/[^\P{Cc}\n\t]/gu, "").trimEnd();
  const first = shown.length - shown.trimStart().length;
  return shown.slice(shown.lastIndexOf("\n", first) + 1); // spaces before the first word can be code
}

/** How long the server says it is: a face is one, and not the two that a string has. */
export const length = (text: string) => [...text].length;
