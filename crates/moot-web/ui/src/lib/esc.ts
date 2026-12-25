/** The Esc that has closed an edit, for the other listeners on the window: it closes one thing. Not `defaultPrevented`: a tooltip that goes sets that, and does not count. */
export const taken = new WeakSet<Event>();
