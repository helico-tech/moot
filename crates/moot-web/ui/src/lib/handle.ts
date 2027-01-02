/** Letters that are more than a letter with an accent. */
const LETTERS: Record<string, string> = { ø: "o", æ: "ae", ß: "ss", ł: "l", đ: "d", ð: "d", þ: "th", œ: "oe", ı: "i" };

/** A handle made from a name, while somebody has not typed one: "Fleur Daniëls" is fleur-daniels. Empty when the name has no letter for it. */
export const handleFrom = (name: string) =>
  name
    .toLowerCase()
    .replace(/[øæßłđðþœı]/g, (letter) => LETTERS[letter]!)
    .normalize("NFD") // an accent is then a character of its own, and goes
    .trim()
    .replace(/\s+/g, "-")
    .replace(/[^a-z0-9_-]/g, "")
    .replace(/^[^a-z]+/, "")
    .slice(0, 32)
    .replace(/[^a-z0-9]+$/, "");

/** The address of a workspace made from its name, in the same way: "Stroopwafel Software" is stroopwafel-software. */
export const addressFrom = (name: string) => handleFrom(name).replace(/[_-]+/g, "-");
