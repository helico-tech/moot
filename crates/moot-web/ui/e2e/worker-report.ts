import type { FullConfig, Reporter, Suite, TestCase, TestError, TestResult } from "@playwright/test/reporter";

// What was expected and what came, and the failing source lines. A sign-in URL, a cookie or a key in it becomes "…".
// Never the action log, captured stdout or attachments: those can contain a DOM snapshot or a whole form.
const KEY = /(#|[?&][\w-]+=)[^\s"'<>&]+|(?<![\w-])(?!ERR_[A-Z_]+\b)[\w-]{20,}/g;
export const reason = (message = "") =>
  message.replace(/\x1b\[[0-9;]*m/g, "").split(/\n\s*Call log:/)[0]!.replace(KEY, (_, start = "") => `${start}…`)
    .split("\n").filter((line) => line.trim()).slice(0, 12).map((line) => `    ${line.trimEnd().slice(0, 300)}`).join("\n");

function failure(error: TestError) {
  console.log(reason(error.message ?? error.value));
  const lines = [...(error.stack ?? "").matchAll(/\/e2e\/([\w./-]+\.ts:\d+:\d+)/g)].map((match) => match[1]);
  console.log(`  ${lines.join(" ← ") || "Playwright failure"}`);
}

export default class WorkerReport implements Reporter {
  printsToStdio() { return true; }
  onBegin(_: FullConfig, suite: Suite) { console.log(`Worker: ${suite.allTests().length} browser cases`); }
  onError(error: TestError) { failure(error); }
  onTestEnd(test: TestCase, result: TestResult) {
    const status = result.status === "skipped" ? "SKIP" : result.status === test.expectedStatus ? "PASS" : "FAIL";
    console.log(`${status} ${test.titlePath().slice(1).join(" › ")} (${(result.duration / 1000).toFixed(1)}s)`);
    if (result.status !== test.expectedStatus) {
      result.errors.forEach(failure);
      for (const { type, description } of result.annotations) if (type === "focus") console.log(`  ${description}`);
    }
  }
}
