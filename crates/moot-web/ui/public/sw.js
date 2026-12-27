// Pushes only. No fetch handler and no cache: moot needs its server (docs/vision.md). Its scope is one workspace.
self.addEventListener("install", () => self.skipWaiting());

self.addEventListener("push", (event) => {
  const { title, body, url, tag } = event.data.json();
  // Always shown: a browser takes the subscription away of whoever keeps quiet about a push.
  event.waitUntil(self.registration.showNotification(title, { body, tag, icon: "/icon-192.png", badge: "/badge-96.png", data: { url } }));
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(open(event.notification.data.url));
});

/** In a window of this workspace, or in a new one. A page of another workspace stays as it is. */
async function open(url) {
  const home = new URL(self.registration.scope).pathname; // `/harbour-bikes/`
  const all = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const windows = all.filter((one) => `${new URL(one.url).pathname}/`.toLowerCase().startsWith(home));
  const app = windows.find((one) => one.visibilityState === "visible") ?? windows[0];
  if (!app) return self.clients.openWindow(url);
  app.postMessage({ open: url }); // the page goes there itself, and loses nothing: app/push.ts
  await app.focus();
}
