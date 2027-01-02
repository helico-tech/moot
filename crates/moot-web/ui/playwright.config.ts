import { cpus } from "node:os";
import { defineConfig } from "@playwright/test";

// The full browser: the headless shell refuses notifications. `moot.test` is this machine as another one on the
// network sees it: plain HTTP on a name that is not localhost. Where a browser finds `moot.localhost` by itself is not up to us.
const hosts = "--host-resolver-rules=MAP moot.test 127.0.0.1, MAP moot.localhost 127.0.0.1";
const worker = !!process.env.MOOT_E2E_WORKER;
const chromium = { channel: "chromium", launchOptions: { args: worker ? [`--ignore-certificate-errors-spki-list=${process.env.MOOT_E2E_PIN}`, "--host-resolver-rules=MAP localhost 127.0.0.1, MAP 127.0.0.1 127.0.0.1, MAP * ~NOTFOUND"] : [hosts] } };
// Drawn by the graphics card, round corners differ by a shade from one run to the next, and so does the picture's sha256.
const camera = { channel: "chromium", launchOptions: { args: [hosts, "--disable-gpu-rasterization"] } };
const others = ["**/shots/**", "**/speed.spec.ts"];
// On a Mac, WebKit has the window server make its pictures and videos, which are never freed there. After some thousand tests it
// held 50 000 of them, 123 GB, and crashed, and with it everybody's login. GitHub runs these tests on Linux.
const onMac = process.platform === "darwin";

export default defineConfig({
  testDir: "e2e",
  globalSetup: worker ? "./e2e/worker-setup.ts" : undefined,
  outputDir: worker ? "../../../target/browser-results" : "test-results",
  preserveOutput: worker ? "never" : "always",
  fullyParallel: true,
  forbidOnly: true,
  retries: 0,
  // A third of a person's own machine, which has other work. More than 6 was slower on 18 cores.
  workers: process.env.CI ? 4 : Math.max(2, Math.min(6, Math.floor(cpus().length / 3))),
  timeout: 30_000,
  expect: { timeout: 5_000 },
  reporter: worker ? [["./e2e/worker-report.ts"], ["./e2e/places.ts"]] : [["list"], ["./e2e/shots/report.ts"], ["./e2e/places.ts"]],
  projects: [
    { name: "chromium", testIgnore: others, use: chromium },
    { name: "webkit", testIgnore: onMac ? "**" : others, grep: /@webkit/, use: { browserName: "webkit" } },
    { name: "shots", testDir: "e2e/shots", testIgnore: "site.spec.ts", timeout: 90_000, use: camera },
    { name: "speed", testMatch: "speed.spec.ts", workers: 1, use: chromium },
    { name: "site", testMatch: "shots/site.spec.ts", use: camera },
  ],
  use: {
    locale: "en-US",
    timezoneId: "UTC",
    serviceWorkers: "block",
    ...(worker && { screenshot: "off" as const, ignoreHTTPSErrors: true, proxy: { server: "http://127.0.0.1:1", bypass: "localhost,127.0.0.1" } }),
    trace: worker ? "off" : "retain-on-failure",
    video: worker ? "off" : "retain-on-failure",
    contextOptions: { reducedMotion: "reduce" },
  },
});
