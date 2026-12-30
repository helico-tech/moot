import type { FullConfig, Reporter, Suite, TestCase, TestError, TestResult } from "@playwright/test/reporter";

// Assertions and action logs can contain a sign-in URL, a cookie, a form value or a DOM snapshot.
// Report the case and failing source lines instead. Never include captured stdout or attachments.
function failure(error: TestError) {
  const lines = [...(error.stack ?? "").matchAll(/\/e2e\/([\w./-]+\.ts:\d+:\d+)/g)].map((match) => match[1]);
  console.log(`  ${lines.join(" ← ") || "Playwright failure"}`);
}

export default class WorkerReport implements Reporter {
  printsToStdio() { return true; }
  onBegin(_: FullConfig, suite: Suite) { console.log(`Worker: ${suite.allTests().length} browser cases`); }
  onError(error: TestError) { failure(error); }
  onTestEnd(test: TestCase, result: TestResult) {
    const status = result.status === "skipped" ? "SKIP" : result.status === test.expectedStatus ? "PASS" : "FAIL";
    console.log(`${status} ${test.titlePath().slice(1).join(" › ")}`);
    if (result.status !== test.expectedStatus) result.errors.forEach(failure);
  }
}
