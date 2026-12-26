/**
 * F6: gives the focus to the next area of the page, or with `step` -1 to the one before it. The sidebar, the conversation, the
 * box to write in, the right pane; only those that one sees. Says whether there was another one to go to.
 */
export function goToArea(frame: Element, step: 1 | -1) {
  const seen = (selector: string) => [...frame.querySelectorAll<HTMLElement>(selector)].find((el) => el.checkVisibility({ visibilityProperty: true }));
  const nav = seen("nav"), main = seen("main"), box = seen("main [data-slot=composer]:not(article *)"), pane = seen("aside");
  /** An area, and what in it has the focus: the first of these that there is. */
  const area = (el: HTMLElement | undefined, ...stops: string[]) => (el ? [{ el, to: stops.map((stop) => el.querySelector<HTMLElement>(stop)).find(Boolean) ?? el }] : []);
  const there = [
    ...area(nav, "li [tabindex='0']", "[aria-current=page]", "a, button"),
    ...(nav && main?.contains(nav) ? [] : area(main, "[role=log] article[tabindex='0']")), // the home page of a phone is the sidebar
    ...area(box, "textarea"),
    ...area(pane),
  ];
  const at = there.findLastIndex(({ el }) => el.contains(document.activeElement));
  const next = there[at < 0 && step < 0 ? there.length - 1 : (at + step + there.length) % there.length];
  if (!next || next === there[at]) return false;
  next.to.focus();
  return true;
}
