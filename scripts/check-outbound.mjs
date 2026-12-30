// App fixtures must never fall back to workerd's network, even after a sender is enabled.
const refused = { type: 'fetcher', handler: () => new Response(null, { status: 403 }) };
export function isolated(worker) {
  return { ...worker, dev: { ...worker.dev, outboundService: worker.dev?.outboundService ?? refused } };
}
