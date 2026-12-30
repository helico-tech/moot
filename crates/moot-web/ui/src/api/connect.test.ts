import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { connect } from "./events";

/* What a client must do: contract.md, section 5. */

class Socket {
  static all: Socket[] = [];
  onopen?: () => void;
  onmessage?: (message: { data: string }) => void;
  onclose?: (event: { code: number; reason: string }) => void;
  closed = false;
  readonly url: string;
  constructor(url: string) { this.url = url; Socket.all.push(this); }
  close() { this.closed = true; }
  says(event: object) { this.onmessage?.({ data: JSON.stringify({ at: 1, ...event }) }); }
}
const last = () => Socket.all.at(-1)!;
const ping = { type: "ping", seq: 5, data: { version: "1.0.0" } };
const on = { event: vi.fn(), live: vi.fn(), up: vi.fn(), lost: vi.fn(), reset: vi.fn(), signedOut: vi.fn(), others: vi.fn() };
const START = 1_000_000;

beforeEach(() => {
  vi.useFakeTimers({ now: START });
  vi.spyOn(Math, "random").mockReturnValue(1); // the whole wait
  vi.stubGlobal("WebSocket", Socket);
  vi.stubGlobal("window", new EventTarget());
  vi.stubGlobal("document", Object.assign(new EventTarget(), { hidden: false }));
});
afterEach(() => {
  Socket.all = [];
  vi.clearAllMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("it waits longer after each failure, and from the start again once a connection has lasted", () => {
  const { stop } = connect(5, on);
  const wait = (code = 1006) => {
    last().onclose!({ code, reason: "" });
    return (on.lost.mock.lastCall![0] as number) - Date.now();
  };
  const next = (ms: number) => {
    const before = Socket.all.length;
    vi.advanceTimersByTime(ms - 1);
    expect(Socket.all).toHaveLength(before);
    vi.advanceTimersByTime(1);
    expect(Socket.all).toHaveLength(before + 1);
  };
  for (const seconds of [1, 2, 4, 8, 16, 30, 30]) {
    expect(wait()).toBe(seconds * 1000);
    next(seconds * 1000);
  }
  // One that opens and closes at once is not a good one.
  last().onopen!();
  expect(wait(1001)).toBe(30_000);
  next(30_000);
  last().onopen!();
  vi.advanceTimersByTime(30_001);
  expect(wait(4408)).toBe(1000);
  next(1000);
  expect(wait(4429), "too many connections").toBe(30_000);
  next(30_000);
  stop();
  vi.advanceTimersByTime(100_000);
  expect(last().closed).toBe(true);
  expect(Socket.all).toHaveLength(11);
});

test("even the shortest waits grow when each connection lasts just long enough for a ping", () => {
  vi.mocked(Math.random).mockReturnValue(0);
  const { stop } = connect(5, on);
  expect(Socket.all).toHaveLength(1);
  for (const delay of [500, 1000, 2000, 4000, 8000, 15_000, 15_000]) {
    const opened = Socket.all.length, seq = 5 + opened;
    last().onopen!();
    last().says({ ...ping, seq });
    expect(on.up).toHaveBeenCalledTimes(opened);
    last().onclose!({ code: 1006, reason: "" });
    expect(on.lost).toHaveBeenLastCalledWith(Date.now() + delay);
    vi.advanceTimersByTime(delay - 1);
    expect(Socket.all).toHaveLength(opened);
    vi.advanceTimersByTime(1);
    expect(Socket.all).toHaveLength(opened + 1);
    expect(last().url).toBe(`/test/api/v1/events?since=${seq}`);
  }
  stop();
});

test("35 seconds of silence are a lost connection, and it goes on after the last event", () => {
  const { stop } = connect(5, on);
  last().says(ping);
  last().says(ping);
  expect(on.live).toHaveBeenLastCalledWith("1.0.0");
  expect(on.up).toHaveBeenCalledOnce();
  last().says({ type: "user.created", seq: 9, data: {} });
  last().says({ type: "user.created", seq: 9, data: {} }); // the same one again
  last().says({ type: "typing", seq: null, data: {} });
  expect(on.event).toHaveBeenCalledTimes(2);
  vi.advanceTimersByTime(34_999);
  expect(on.lost).not.toHaveBeenCalled();
  const old = last();
  vi.advanceTimersByTime(1);
  expect(on.lost).toHaveBeenCalledOnce();
  expect(old.closed).toBe(true);
  vi.advanceTimersByTime(1000);
  expect(last().url).toBe("/test/api/v1/events?since=9");
  // What the old one still has to say is not for anybody.
  old.says({ type: "user.created", seq: 10, data: {} });
  old.onclose!({ code: 1006, reason: "" });
  expect(on.event).toHaveBeenCalledTimes(2);
  expect(Socket.all).toHaveLength(2);
  last().says(ping);
  expect(on.up).toHaveBeenCalledTimes(2);
  stop();
});

test("`now` does not wait", () => {
  const { stop, now } = connect(5, on);
  last().onclose!({ code: 1006, reason: "" });
  now();
  expect(Socket.all).toHaveLength(2);
  vi.advanceTimersByTime(2000);
  expect(Socket.all, "the try that it was waiting for is off").toHaveLength(2);
  stop();
  now();
  expect(Socket.all).toHaveLength(2);
});

test("a stream that is signed out opens once more: another tab can have changed the cookie", () => {
  const { stop } = connect(5, on), out = () => last().onclose!({ code: 4401, reason: "signed out" });
  const waits = (before: number) => {
    vi.advanceTimersByTime(199);
    expect(Socket.all).toHaveLength(before);
    vi.advanceTimersByTime(1); // by then the browser has the new cookie
    expect(Socket.all).toHaveLength(before + 1);
  };
  out();
  waits(1);
  last().says(ping);
  out();
  waits(2);
  expect(on.signedOut).not.toHaveBeenCalled();
  expect(on.lost).not.toHaveBeenCalled();
  out();
  expect(on.signedOut).toHaveBeenCalledExactlyOnceWith("signed out");
  vi.advanceTimersByTime(100_000);
  expect(Socket.all).toHaveLength(3);
  stop();
});

test("a session with a new cookie is no sign-out: the stream comes back with it", () => {
  const { stop } = connect(5, on);
  last().onclose!({ code: 1001, reason: "new cookie" });
  vi.advanceTimersByTime(1000);
  expect(Socket.all).toHaveLength(2);
  expect(on.signedOut).not.toHaveBeenCalled();
  stop();
});

test("a reset and an address that is wrong start over, a sign-out ends it, and none of them connects again", () => {
  const ends = [
    [() => last().says({ type: "reset", data: {} }), on.reset],
    [() => last().onclose!({ code: 1000, reason: "reset" }), on.reset],
    [() => last().onclose!({ code: 4400, reason: "" }), on.reset],
    [() => last().onclose!({ code: 4401, reason: "deactivated" }), on.signedOut],
  ] as const;
  for (const [end, heard] of ends) {
    vi.clearAllMocks();
    connect(5, on);
    const opened = Socket.all.length;
    end();
    expect(heard).toHaveBeenCalledOnce();
    vi.advanceTimersByTime(100_000);
    window.dispatchEvent(new Event("online"));
    expect(Socket.all).toHaveLength(opened);
    expect(on.lost).not.toHaveBeenCalled();
  }
  expect(on.signedOut).toHaveBeenCalledWith("deactivated");
});
