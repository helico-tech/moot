# What the second security review of 0.11.0 left open on Cloudflare

Reviewed at 0ca207d5, verdict: release. Three minor points, for after 0.11.0:

- Two members who work together can take all eight upload parts, so that the uploads of others wait. Serve the waiting account that holds least first.
- An inline picture over MCP reserves 12 times its size and does not wait. Two of 600 KB at once from one account: the second gets a 503. Let it wait a
  moment, as the parts of an upload do (`worker.mjs`, `#download`).
- When one workspace uses up the shared time to start, a later one in the same request is marked as failed without having been tried, and gets no extra
  time to start for 30 seconds. Mark it only after `start` was sent (`worker.mjs`, `send`).
