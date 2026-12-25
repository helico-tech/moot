/** A handle made from a name, while somebody has not typed one: "Lucía Fernández" is lucia-fernandez. Empty when the name has no letter for it. */
export const handleFrom = (name: string) =>
  name
    .normalize("NFD") // an accent is then a character of its own, and goes
    .toLowerCase()
    .trim()
    .replace(/\s+/g, "-")
    .replace(/[^a-z0-9._-]/g, "")
    .replace(/^[^a-z]+/, "")
    .slice(0, 32)
    .replace(/[^a-z0-9]+$/, "");
