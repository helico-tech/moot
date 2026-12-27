const conversation = (path: string) => /\/c\/([^/]+)/.exec(path)?.[1];
const depth = (path: string) => path.split("/").filter(Boolean).length;

/**
 * How a phone shows that one page gives way to another: one that opens comes `in`, and Back takes it `out`. Nothing moves from one
 * conversation to another, nor when an address only becomes another one for the same page. `by`: so many steps in the browser's history.
 * An arrow can also put the page that it leads to in the place of this one: `by` is 0 then, and the shorter address is the way back.
 */
export function slideOf(from: string, to: string, by: number) {
  const here = conversation(from), there = conversation(to);
  if (from === to || (here !== undefined && there !== undefined && here !== there)) return undefined;
  const way = by || Math.min(0, depth(to) - depth(from));
  return way > 0 ? "in" : way < 0 ? "out" : undefined;
}

let left = false;
/** Whether somebody has left the page that still stands here, for as long as the browser takes to draw it: a frame or two. What comes in there nobody has seen. */
export const isLeft = () => left;
export const leave = (yes: boolean) => { left = yes; };
