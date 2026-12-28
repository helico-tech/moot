import { useEffect, useSyncExternalStore } from "react";
import { useNavigate } from "react-router";
import { ApiError, call, numberOf } from "@/api/client";
import { toast } from "@/components/ui/toast";
import { base, within } from "@/lib/address";
import { isApple } from "@/lib/device";
import { inUse, keep, kept, keptBy } from "@/lib/kept";

/*
 * Notifications of this workspace on this device: ui.md, 5.13, "Notifications". `public/sw.js` shows them, also when moot is closed.
 * This browser keeps `on` or `off` for what somebody chose here: another person who signs in here has chosen nothing.
 */

/** `install`: an iPhone has them only for what is on its Home Screen. `none`: this browser has none at all. */
type Pushes = "on" | "off" | "blocked" | "install" | "none";
/** With the address in it: what the browser says of a subscription is the address that it is for. */
const choiceAt = (address: string) => `push${address}`;

/** Why there is no switch, and what to do about it. */
export const WHY = {
  // An iPhone has them only for an app on the Home Screen, and that has no browser around it.
  blocked: isApple() ? "Notifications from moot are turned off on this device. Turn them on in the Settings app, under Notifications, moot." : "Your browser blocks notifications from moot. Allow them in the browser’s site settings.",
  install: "To get notifications on this device, add moot to your Home Screen: Share, then Add to Home Screen. Then open it there and turn them on.",
  none: "This browser can’t show notifications from moot.",
};

const canPush = () => "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;

function pushes(at = base()): Pushes {
  if (!canPush()) return isApple() && !matchMedia("(display-mode: standalone)").matches ? "install" : "none";
  if (Notification.permission === "denied") return "blocked";
  return Notification.permission === "granted" && kept(choiceAt(at)) === "on" ? "on" : "off";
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

const choose = (choice: "on" | "off" | "", at = base()) => { keep(choiceAt(at), choice); tell(); };

/** One at a time, over all tabs and workspaces: one that starts would find a subscription that another is still making, and nobody's. */
const inTurn = <T>(work: () => Promise<T>) => navigator.locks.request("moot.push", work);

/** The worker of a workspace, once it runs. Not `ready`: that waits without end on a page that was loaded at `/harbour-bikes`, which is outside `/harbour-bikes/`. */
async function worker(at = base()) {
  const registration = await navigator.serviceWorker.register("/sw.js", { scope: `${at}/` }), comes = registration.installing ?? registration.waiting;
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

function send(subscription: PushSubscription, at = base(), secret: string | null = null) {
  const { endpoint = "", keys: { p256dh = "", auth = "" } = {} } = subscription.toJSON();
  return sure(() => call("push.keep", { endpoint, p256dh, auth, secret }, undefined, at));
}

/**
 * From a press, and before anything else is waited for: a browser asks for the permission only then. Says how it is after that.
 * `at` and `secret`: for the workspace of a question, on the page where somebody said yes to it. There it is done also when it was on.
 */
export async function turnOn(at = base(), secret?: string): Promise<Pushes> {
  const now = pushes(at);
  if (now !== "off" && !(now === "on" && secret)) return now;
  const answer = await Notification.requestPermission();
  tell();
  if (answer !== "granted") return pushes(at);
  await inTurn(async () => {
    const manager = await worker(at), { key } = await call("push.key", {}, undefined, at);
    await (await manager.getSubscription())?.unsubscribe(); // it can be for another key
    choose("on", at); // before it is: when somebody leaves the page now, the next one finishes it, and does not take it for somebody else's
    let subscription: PushSubscription | undefined;
    try {
      subscription = await manager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
      await send(subscription, at, secret);
    } catch (error) {
      choose("", at);
      await subscription?.unsubscribe();
      throw error;
    }
  });
  return pushes(at);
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

/** In this workspace, on every device that I have. The others hear of it when moot opens there: `startPushes`. */
export const turnOffAll = () => inTurn(async () => {
  await sure(() => call("push.unsubscribe", {}));
  choose("off");
  if (canPush()) await (await (await worker()).getSubscription())?.unsubscribe();
});

/** What to say when it could not be turned on. */
export const whyNot = (error: unknown) => (error instanceof ApiError && error.code !== "network" ? error.message : "Can’t turn on notifications on this device. Try again.");

/** For somebody who has just said what they want to hear about. Who turned them off on this device has chosen that, unless they press `here` for it. */
export async function wantPushes(here = false) {
  if (!here && kept(choiceAt(base())) === "off") return;
  try {
    const now = await turnOn();
    if (now !== "on" && now !== "off") toast(WHY[now]);
  } catch (error) {
    toast(whyNot(error), { kind: "error", number: numberOf(error) });
  }
}

const registrations = () => navigator.serviceWorker.getRegistrations();
/** Takes away the notifications that this device still shows: they have the text of messages. */
const close = async (registration: ServiceWorkerRegistration) => { for (const shown of await registration.getNotifications()) shown.close(); };

/**
 * Ends the subscriptions in this browser, in every workspace that does not keep its own, and what it still shows of them.
 * One that fails holds up no other, and the next page tries it again.
 */
async function end(keeps: (address: string) => boolean) {
  await Promise.allSettled((await registrations()).map(async (registration) => {
    if (keeps(new URL(registration.scope).pathname.slice(0, -1))) return;
    await close(registration); // a browser can take long to end it
    try {
      await (await registration.pushManager.getSubscription())?.unsubscribe();
    } finally { // and once more: another one could still come until then
      await close(registration);
    }
  }));
}

/**
 * On every page that knows who is signed in, one of the server too. What this account did not turn on is somebody else's, who did not sign out:
 * it goes in every workspace, or their messages would still be shown here. The server ends the pushes together with a session, and a browser
 * can end them too: so what is on in this workspace is said again, with this session.
 */
export async function startPushes(account: number) {
  if (!canPush()) return;
  void navigator.permissions?.query({ name: "notifications" }).then((permission) => { permission.onchange = tell; }, () => {});
  try {
    await inTurn(async () => {
      await end((address) => keptBy(account, choiceAt(address), "on"));
      if (!base()) return;
      const subscription = await (await worker()).getSubscription(), on = kept(choiceAt(base())) === "on";
      if (!on) return;
      if (!subscription) return choose("");
      try { await send(subscription); } catch (error) {
        if (!(error instanceof ApiError && error.code === "gone")) throw error;
        choose("off"); // they turned them off on all their devices, on another one
        await subscription.unsubscribe();
      }
    });
  } catch { /* the next page tries it again */ }
}

/** Nobody is signed in here any more: their subscriptions and notifications go, in every workspace. The server has forgotten them already. */
export async function endPushes() {
  if (canPush()) await inTurn(async () => { if (!inUse()) await end(() => false); });
}

/** For the sign-in page. Who was signed out from another device keeps what they chose here for when they are back; the messages that are shown go. */
export async function hidePushes() {
  if (canPush()) await inTurn(async () => { await Promise.allSettled((await registrations()).map(close)); });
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
