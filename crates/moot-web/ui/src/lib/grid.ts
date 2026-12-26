/** Where an arrow key goes in a grid of groups, each with so many cells and a last row that may be short. It stops at both ends. */
export function step(sizes: number[], at: number, key: string, columns: number) {
  const last = sizes.reduce((sum, size) => sum + size, 0) - 1;
  if (key === "ArrowLeft") return Math.max(0, at - 1);
  if (key === "ArrowRight") return Math.min(last, at + 1);
  let group = 0, from = 0;
  while (at >= from + sizes[group]!) from += sizes[group++]!;
  const place = at - from, column = place % columns, size = sizes[group]!;
  if (key === "ArrowDown") {
    if (place + columns < size) return at + columns;
    // From above the short end of the last row to its last cell, and from the last row to the next group.
    if (Math.floor(place / columns) < Math.floor((size - 1) / columns)) return from + size - 1;
    const next = sizes[group + 1];
    return next === undefined ? at : from + size + Math.min(column, next - 1);
  }
  if (place >= columns) return at - columns;
  const before = sizes[group - 1];
  return before === undefined ? at : from - before + Math.min(before - 1, Math.floor((before - 1) / columns) * columns + column);
}
