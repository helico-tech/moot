import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, test } from "./fixtures";
import { OWNER, signIn } from "./person";

// What another site can do in the name of somebody who is signed in here: nothing (docs/design/testing.md, section 9.4).

/** The page of an attacker, which knows the address of our server. `tries` tells how each try went. */
const attack = (ours: string) => `<!doctype html><title>attacker</title>
<iframe src="${ours}/test"></iframe>
<form method="post" enctype="text/plain" action="${ours}/api/v1/auth.logout" target="answer"><input name='{"nothing":"' value='"}'></form>
<iframe name="answer"></iframe>
<script>
  const post = (op, init) => fetch("${ours}" + op, { method: "POST", credentials: "include", body: "{}", ...init })
    .then(async (answer) => answer.type + " " + await answer.text(), (error) => String(error));
  const stream = new Promise((done) => {
    const socket = new WebSocket("${ours.replace("http", "ws")}/test/api/v1/events?since=0");
    socket.onmessage = ({ data }) => done("heard " + data);
    socket.onclose = ({ code }) => done("closed " + code);
  });
  const json = { headers: { "content-type": "application/json" } }, text = { headers: { "content-type": "text/plain" } };
  window.tries = async () => ({
    text: await post("/api/v1/auth.logout", text),
    blind: await post("/api/v1/auth.logout", { ...text, mode: "no-cors" }),
    json: await post("/api/v1/auth.logout", json),
    read: await post("/test/api/v1/client.boot", text),
    stream: await stream,
  });
  document.forms[0].submit();
</script>`;

for (const [host, cookie] of [["localhost", true], ["127.0.0.1", false]] as const) {
  test(`a page on another ${cookie ? "port of the same host" : "site"} gets nowhere`, async ({ page, context, server, expectErrors }) => {
    await server.setup();
    await signIn(context, server, OWNER);
    const answers: number[] = [];
    context.on("response", (answer) => { if (answer.url() === `${server.url}/api/v1/auth.logout`) answers.push(answer.status()); });
    // Blocked by CORS, refused by the server, or kept out of the frame.
    expectErrors(/CORS policy/, /ERR_FAILED/, /WebSocket/, /401/, /403/, /404/, /frame-ancestors|X-Frame-Options/, /ERR_BLOCKED_BY_RESPONSE/);

    const site = createServer((_, answer) => answer.setHeader("content-type", "text/html").end(attack(server.url)));
    await new Promise<void>((listening) => { site.listen(0, "127.0.0.1", listening); });
    try {
      await page.goto(`http://${host}:${(site.address() as AddressInfo).port}/`);
      const tries = await page.evaluate(() => (window as unknown as { tries: () => Promise<Record<string, string>> }).tries());
      const blocked = "TypeError: Failed to fetch";
      expect(tries).toEqual({ text: blocked, blind: "opaque ", json: blocked, read: blocked, stream: cookie ? "closed 1006" : "closed 4401" });
      const [moot, answer] = page.frames().slice(1);
      expect(await moot!.locator("body").innerText(), "moot in a frame").not.toContain("Test");
      expect(moot!.url()).not.toContain(server.url);
      await expect(answer!.locator("body")).toContainText(cookie ? '"code":"forbidden"' : '"code":"unauthorized"');
    } finally {
      await new Promise((closed) => { site.close(closed); site.closeAllConnections(); });
    }

    // The form and the blind try came through. With the cookie the server sees another site, and without it nobody.
    expect(answers).toEqual(Array(2).fill(cookie ? 403 : 401));

    // She is still signed in.
    await page.goto(server.url);
    await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
  });
}
