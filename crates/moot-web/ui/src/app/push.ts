import { useEffect, useSyncExternalStore } from "react";
import { useNavigate } from "react-router";
import { ApiError, call } from "@/api/client";
import { toast } from "@/components/ui/toast";
import { base, within } from "@/lib/address";
import { isApple } from "@/lib/device";
import { inUse, keep, kept } from "@/lib/kept";

/*
 * Notifications of this workspace on this device: ui.md, 5.13, "Notifications". `public/sw.js` shows them, also when moot is closed.
 * This browser keeps `on` or `off` for what somebody chose here: another person who signs in here has chosen nothing.
 */

/** `install`: an iPhone has them only for what is on its Home Screen. `none`: this browser has none at all. */
type Pushes = "on" | "off" | "blocked" | "install" | "none";
const CHOICE = "push";

/** Why there is no switch, and what to do about it. */
export const WHY = {
  blocked: "Your browser blocks notifications from moot. Allow them in the browser’s site settings.",
  install: "Add moot to your Home Screen first: Share, then Add to Home Screen.",
  none: "This browser can’t show notifications from moot.",
};

const canPush = () => "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;

function pushes(): Pushes {
  if (!canPush()) return isApple() && !matchMedia("(display-mode: standalone)").matches ? "install" : "none";
  if (Notification.permission === "denied") return "blocked";
  return Notification.permission === "granted" && kept(CHOICE) === "on" ? "on" : "off";
}

const watchers = new Set<() => void>();
const tell = () => { for (const watcher of watchers) watcher(); };
function watch(changed: () => void) {
  watchers.add(changed);
  window.addEventListener("storage", changed); // another tab
  document.addEventListener("visibilitychange", changed); // back from the settings of the browser
  return () => {
    watchers.delete(changed);
    window.removeEventListener("storage", changed);
    document.removeEventListener("visibilitychange", changed);
  };
}
export const usePushes = () => useSyncExternalStore(watch, pushes);

const choose = (choice: "on" | "off" | "") => { keep(CHOICE, choice); tell(); };

/** One at a time, over all tabs: one that starts would find a subscription that another is still making, and nobody's. */
const inTurn = <T>(work: () => Promise<T>) => navigator.locks.request(`moot.push${base()}`, work);

/** The worker of this workspace, once it runs. Not `ready`: that waits without end on a page that was loaded at `/harbour-bikes`, which is outside `/harbour-bikes/`. */
async function worker() {
  const registration = await navigator.serviceWorker.register("/sw.js", { scope: `${base()}/` }), comes = registration.installing ?? registration.waiting;
  if (!registration.active && comes) {
    await new Promise<void>((done, fail) => comes.addEventListener("statechange", () => {
      if (comes.state === "activated") done();
      if (comes.state === "redundant") fail(new Error("the service worker did not start"));
    }));
  }
  return registration.pushManager;
}

/** Once more after no answer. Who leaves the page breaks off what is on its way: that is no failure, and a page that goes does not get past the wait. */
async function sure(ask: () => Promise<unknown>) {
  try {
    await ask();
  } catch (error) {
    if (!(error instanceof ApiError && error.code === "network")) throw error;
    await new Promise((later) => setTimeout(later, 1000));
    await ask();
  }
}

function send(subscription: PushSubscription) {
  const { endpoint = "", keys: { p256dh = "", auth = "" } = {} } = subscription.toJSON();
  return sure(() => call("push.subscribe", { endpoint, p256dh, auth }));
}

/** From a press, and before anything else is waited for: a browser asks for the permission only then. Says how it is after that. */
export async function turnOn(): Promise<Pushes> {
  if (pushes() !== "off") return pushes();
  const answer = await Notification.requestPermission();
  tell();
  if (answer !== "granted") return pushes();
  await inTurn(async () => {
    const manager = await worker(), { key } = await call("push.key", {});
    await (await manager.getSubscription())?.unsubscribe(); // it can be for another key
    choose("on"); // before it is: when somebody leaves the page now, the next one finishes it, and does not take it for somebody else's
    let subscription: PushSubscription | undefined;
    try {
      subscription = await manager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
      await send(subscription);
    } catch (error) {
      choose("");
      await subscription?.unsubscribe();
      throw error;
    }
  });
  return pushes();
}

export const turnOff = () => inTurn(async () => {
  const subscription = await (await worker()).getSubscription();
  choose("off");
  if (!subscription) return;
  try {
    await sure(() => call("push.unsubscribe", { endpoint: subscription.endpoint }));
  } catch (error) {
    choose("on");
    throw error;
  }
  await subscription.unsubscribe();
});

/** What to say when it could not be turned on. */
export const whyNot = (error: unknown) => (error instanceof ApiError && error.code !== "network" ? error.message : "Can’t turn on notifications on this device. Try again.");

/** For somebody who has just said what they want to hear about. Who turned them off on this device has chosen that. */
export async function wantPushes() {
  if (kept(CHOICE) === "off") return;
  try {
    const now = await turnOn();
    if (now !== "on" && now !== "off") toast(WHY[now]);
  } catch (error) {
    toast(whyNot(error), { kind: "error" });
  }
}

/** Once somebody is signed in. The server ends the pushes together with a session, and a browser can end them too: so what is on is said again, with this session. What somebody else had here goes. */
export async function startPushes() {
  if (!canPush()) return;
  void navigator.permissions?.query({ name: "notifications" }).then((permission) => { permission.onchange = tell; }, () => {});
  try {
    await inTurn(async () => {
      const subscription = await (await worker()).getSubscription(), on = kept(CHOICE) === "on";
      if (subscription && on) await send(subscription);
      else if (subscription) await subscription.unsubscribe();
      else if (on) choose("");
    });
  } catch { /* the next page tries it again */ }
}

/** Nobody is signed in here any more: their subscriptions go, in every workspace. The server has forgotten them already. */
export async function endPushes() {
  if (!canPush() || inUse()) return;
  for (const { pushManager } of await navigator.serviceWorker.getRegistrations()) await (await pushManager.getSubscription())?.unsubscribe();
}

/** Goes to the message of a notification that was pressed, when this window is the one that the worker picked. */
export function PressedNotification() {
  const navigate = useNavigate();
  useEffect(() => {
    if (!canPush()) return;
    const go = ({ data }: MessageEvent<{ open: string }>) => {
      const to = within(data.open);
      if (to) navigate(to);
    };
    navigator.serviceWorker.addEventListener("message", go);
    return () => navigator.serviceWorker.removeEventListener("message", go);
  }, [navigate]);
  return null;
}
