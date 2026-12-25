const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;

/** "31 December", and with the year when it is another one. Every browser shows a date like this (ui.md, section 6), and never on two lines. */
export function date(at: number, now = Date.now()) {
  const day = new Date(at), year = day.getFullYear() === new Date(now).getFullYear() ? undefined : "numeric";
  return day.toLocaleDateString("en-GB", { day: "numeric", month: "long", year }).replaceAll(" ", "\u00a0");
}

const ahead = new Intl.RelativeTimeFormat("en-GB");

/** "in 6 days", "in 23 hours", "in 1 minute": how long it is until then, to the nearest whole one. */
export function until(at: number, now = Date.now()) {
  const left = at - now, whole = (unit: number) => Math.round(left / unit);
  if (whole(HOUR) >= 24) return ahead.format(whole(DAY), "day");
  if (whole(MINUTE) >= 60) return ahead.format(whole(HOUR), "hour");
  return ahead.format(Math.max(whole(MINUTE), 1), "minute");
}
