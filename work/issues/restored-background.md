# Chromium once did not show just the background on Back

In [0.9.0 CI](https://github.com/helico-tech/moot/actions/runs/52477616157/attempts/1), `restored.spec.ts` timed out after five seconds comparing a screenshot while the server was paused. The test did not record the differing frame. All 615 browser tests passed on the next run of the same commit, and both Back tests passed ten times each locally. That does not establish why the first comparison failed.

On recurrence, save the expected and last observed frames from the test server, check whether any previous workspace content was visible, and confirm the page came from the back-forward cache. Keep the privacy check. Make sure a failed assertion always resumes the paused test server.
