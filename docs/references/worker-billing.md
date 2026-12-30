# Before a hosted Worker check

Public prices checked 30 December 2026. USD, Workers Paid Standard, SQLite Durable Objects and R2 Standard. These are **not** the account's remaining allowances or a measured cost for moot. Check the subscription, billing period and prices again before each run.

The [test approval](../../work/epics/M5.9-cloudflare.md#hosted-test-approval) covers at most **$5 more in total**. The existing subscription is not part of that amount. No new subscription, plan change or account-wide spending policy change.

## Check the account first

1. In the intended Cloudflare account, check [Billing → Billable Usage](https://developers.cloudflare.com/billing/manage/billable-usage/). With Billing read access, compare **Total usage** with the included amount for each meter below. A zero charge does not say how much remains. Record the time and subscription period, which need not match a calendar month. The dashboard gives daily figures. Allow for other installations, pending usage and prior attempts. Unknown is not zero.
2. Bound the number and lifetime of objects, requests, builds, alarms, retries, stored bytes and log volume before starting. Include public traffic, a failed deployment and cleanup. Count time for every object, not just the front Worker. Stop if a bound or the remaining allowance cannot be verified.
3. For each meter compare the bill **with and without** this run, using Cloudflare's billing units. Leave room for delayed charges. Record actual usage and confirm removal of the temporary copies, deployment, domain, objects and bucket. Carry the balance forward; a new attempt or billing period does not reset the approval.

[Billing → Spend Management](https://developers.cloudflare.com/billing/manage/spend-management/) has separate limits for Workers and Durable Objects. Each affects the whole account, not just this test. They do not cover R2. [Durable Objects limits](https://developers.cloudflare.com/durable-objects/platform/spend-management/) leave some work running, and enforcement can lag. Alerts do not stop usage. None of these guarantees a $5 ceiling.

## What can change the bill

| Meter | Included per month or billing cycle | Beyond that |
|---|---|---|
| [Workers](https://developers.cloudflare.com/workers/platform/pricing/) | 10 million requests and 30 million CPU ms | $0.30 per million requests and $0.02 per million CPU ms. Count requests that run moot before serving assets. |
| [Durable Objects](https://developers.cloudflare.com/durable-objects/platform/pricing/#compute-billing) | 1 million requests and 400,000 GB-s | $0.15 per million requests and $12.50 per million GB-s. Round excess up to whole units. |
| [SQLite](https://developers.cloudflare.com/durable-objects/platform/pricing/#sqlite-storage-backend) | 25 billion rows read, 50 million written, 5 GB-month | $0.001 per million reads, $1 per million writes, $0.20 per GB-month. Include key-value operations, deletes and setting alarms. |
| [R2 Standard](https://developers.cloudflare.com/r2/pricing/) | 1 million Class A, 10 million Class B, 10 GB-month, 100,000 buckets | $4.50 and $0.36 per million operations, rounded up. Budget $0.0185 per GB-month and $0.10 per extra bucket. Existing pay-as-you-go subscriptions from before January 2027 retain $0.015 per GB-month until 15 March 2027. |
| [Workers Builds](https://developers.cloudflare.com/workers/ci-cd/builds/limits-and-pricing/) | 6,000 minutes | $0.005 per minute. A build can run for 20 minutes. Include automatic builds. |
| [Observability](https://developers.cloudflare.com/observability/pricing/) | 50 GB ingested and 10 GB-month stored, shared across products | $0.25 per GB ingested and $0.10 per GB-month stored. Count retention after testing. |

**A single new duration billing unit costs $12.50.** Even one extra GB-second past the included amount can exceed the whole test budget. Count 0.128 GB times each object's seconds active or unable to hibernate. Concurrent calls on the same object share duration. For example, four continuously active objects for one hour use 1,843.2 GB-s, before retries or cleanup. Pending I/O can keep an object running for up to another 15 minutes per operation. Count RPC calls, alarms and socket connections too. For billing only, 20 incoming WebSocket messages count as one request. Outgoing messages are free.

**R2 can also use most of the budget at once.** One extra unit each of Class A and B costs $4.86 before storage. Lists, uploads and multipart writes use Class A. Reads and metadata lookups use Class B. A small or short-lived test is not by itself evidence that it fits.
