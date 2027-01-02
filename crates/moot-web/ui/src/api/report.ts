import { ApiError, type Input, onUnreadable, pathOf } from "./client";

type Report = Input<"client.report">;
const names = ["Error", "AggregateError", "EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError"];

/** Only a frame in our own built scripts. A stack can start with a whole message, even one with line breaks. */
function frame(error: Error) {
  const stack = error.stack ?? "", start = stack.indexOf(error.message);
  const frames = start < 0 ? stack : stack.slice(start + error.message.length);
  for (const line of frames.split("\n")) {
    const match = /(?:@|\(|\s)(https?:\/\/[^/\s]+)(\/assets\/[\w.-]+\.js):(\d{1,10}):(\d{1,10})\)?$/.exec(line);
    if (!match || match[1] !== location.origin) continue;
    const script = `${location.origin}${match[2]}`;
    if (script === import.meta.url || performance.getEntriesByName(script, "resource").length) return `${match[2]}:${match[3]}:${match[4]}`;
  }
}

let version: Report["version"] = "this";
export function markOutdated(older: boolean) { version = older ? "older" : "this"; }

const sent = new Set<string>();
const reported = new WeakSet<Error>();
let page: (() => Report["page"]) | undefined;
let build: string | undefined;

/** Once per place in the code and five at most in the lifetime of this page. Never read or retry the answer. */
export function report(kind: Report["kind"], why: unknown, number?: string | null) {
  try {
    if (!page || sent.size >= 5) return;
    if (why instanceof ApiError || (why instanceof DOMException && why.name === "AbortError")) return;
    const error = why instanceof Error ? why : undefined;
    if (error && reported.has(error)) return;
    const at = error && frame(error), key = at ?? kind;
    if (error) reported.add(error); // even a repeat of an asset failure can reach the error screen
    if (sent.has(key)) return;
    sent.add(key);
    const name = error?.name;
    const input: Report = {
      kind, page: page(), version, build, error: name && names.includes(name) ? name : "other",
      location: version === "this" ? at : undefined, // after an upgrade this file need not be there any more
      request: kind === "answer" && number && /^[0-9a-hjkmnp-tv-z]{8}$/.test(number) ? number : undefined,
    };
    // WebKit sends Origin: null in same-origin mode without a Referer. Pin the destination instead.
    void fetch(location.origin + pathOf("client.report", ""), {
      method: "POST", mode: "cors", redirect: "error", referrer: "", keepalive: true,
      headers: { "content-type": "application/json" }, body: JSON.stringify(input),
    }).catch(() => {});
  } catch { /* Even an error with a broken stack must not lead to another report. */ }
}

/** Installed before the first render, outside React. A picture from somebody's message is not a file of the app. */
export function watchFailures(pattern: () => Report["page"], entry: string) {
  page = pattern;
  const script = new URL(entry);
  if (script.origin === location.origin && /^\/assets\/index-[\w-]{8}\.js$/.test(script.pathname)) build = script.pathname;
  onUnreadable((why, request) => report("answer", why, request));
  window.addEventListener("error", (event) => {
    const target = event.target;
    // Not a failure: the browser only says that it tells the rest of the sizes in the next frame.
    if (event instanceof ErrorEvent && event.message.startsWith("ResizeObserver loop")) return;
    if (event instanceof ErrorEvent) report("uncaught", event.error);
    else if (target instanceof HTMLScriptElement || (target instanceof HTMLLinkElement && target.rel === "stylesheet")) report("asset", undefined);
  }, true);
  window.addEventListener("unhandledrejection", (event) => report("uncaught", event.reason));
}
