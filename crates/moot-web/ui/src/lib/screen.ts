/** Less than this is `low` in index.css, in px. */
const LOW = 272;

/**
 * What the keyboard of a phone leaves of the page, for the style sheet: `--screen`, `--above` and `--keyboard` in index.css. Chrome
 * and Firefox make the page itself smaller (`interactive-widget` in index.html), and then there is nothing to do. Safari lays the
 * keyboard over the page, and pushes the page up until it sees the field.
 */
export function followKeyboard() {
  const seen = window.visualViewport, root = document.documentElement, { style, dataset } = root;
  if (!seen) return;
  const look = () => {
    // With two fingers one makes a part of the page larger. That covers nothing, and one moves it oneself.
    const zoomed = seen.scale > 1.01, height = seen.height * seen.scale, opens = dataset.keyboard === undefined;
    const covered = root.clientHeight - height > 1;
    if (!covered && opens) return;
    if (!zoomed) scrollTo(0, 0); // the page has made room by itself: back to where it was
    if (!covered) {
      for (const name of ["--screen", "--above", "--keyboard"]) style.removeProperty(name);
      delete dataset.keyboard;
      return;
    }
    const above = zoomed ? 0 : seen.offsetTop;
    style.setProperty("--screen", `${height}px`);
    style.setProperty("--above", `${above}px`);
    style.setProperty("--keyboard", `${Math.max(0, root.clientHeight - above - height)}px`);
    dataset.keyboard = height < LOW ? "low" : "";
    if (opens) document.activeElement?.scrollIntoView({ block: "nearest" }); // in a form it can be below the edge by now
  };
  seen.addEventListener("resize", look);
  seen.addEventListener("scroll", look);
}
