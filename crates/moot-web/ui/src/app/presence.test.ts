import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { call } from "@/api/client";
import { tellPresence } from "./presence";

vi.mock("@/api/client", () => ({ call: vi.fn(async () => ({})) }));

let page: EventTarget & { hidden: boolean }, frame: EventTarget, presence: ReturnType<typeof tellPresence>;
/** What was said since the last time. */
const said = () => {
  const all = vi.mocked(call).mock.calls.map(([op, input]) => `${op} ${(input as { state: string }).state}`);
  vi.mocked(call).mockClear();
  return all.map((one) => one.replace("presence.set ", ""));
};
const happens = (type: string, more = {}) => frame.dispatchEvent(Object.assign(new Event(type), more));
const turn = (hidden: boolean) => { page.hidden = hidden; page.dispatchEvent(new Event("visibilitychange")); };

beforeEach(() => {
  vi.useFakeTimers();
  page = Object.assign(new EventTarget(), { hidden: false });
  frame = new EventTarget();
  vi.stubGlobal("document", page);
  vi.stubGlobal("window", frame);
  presence = tellPresence();
  vi.mocked(call).mockClear();
});
afterEach(() => { presence.stop(); vi.useRealTimers(); vi.unstubAllGlobals(); });

test("says active at the start, and at a touch once a minute at most", () => {
  happens("keydown");
  expect(said()).toEqual([]); // no stream yet: nobody would count it
  presence.connected();
  expect(said()).toEqual(["active"]);
  happens("keydown");
  vi.advanceTimersByTime(59_999);
  happens("pointerdown");
  expect(said()).toEqual([]);
  vi.advanceTimersByTime(1);
  expect(said()).toEqual([]); // time alone says nothing
  happens("pointermove", { movementX: 0, movementY: 0 }); // the page moved, not the mouse
  expect(said()).toEqual([]);
  happens("pointermove", { movementX: 3, movementY: 0 });
  happens("focus");
  expect(said()).toEqual(["active"]);
});

test("says away when it is hidden or closed, once, and active when it is back", () => {
  presence.connected();
  said();
  turn(true);
  happens("pagehide");
  happens("keydown");
  expect(said()).toEqual(["away"]);
  turn(false);
  expect(said()).toEqual(["active"]);
  happens("pagehide");
  expect(said()).toEqual(["away"]);
});

test("says it again after every connection", () => {
  presence.connected();
  said();
  presence.lost();
  vi.advanceTimersByTime(120_000);
  happens("keydown");
  expect(said()).toEqual([]);
  presence.connected();
  expect(said()).toEqual(["active"]);
  // Nobody has been here for a while: the server is right that they are away.
  vi.advanceTimersByTime(600_000);
  presence.connected();
  expect(said()).toEqual([]);
  happens("wheel");
  expect(said()).toEqual(["active"]);
  turn(true);
  said();
  presence.connected();
  expect(said()).toEqual(["away"]);
});

test("the next touch says active when the server says that they are away", () => {
  presence.connected();
  said();
  presence.away(); // another tab was hidden
  expect(said()).toEqual([]);
  happens("keydown");
  expect(said()).toEqual(["active"]);
  presence.stop();
  happens("pagehide");
  vi.advanceTimersByTime(60_000);
  happens("keydown");
  expect(said()).toEqual([]);
});
