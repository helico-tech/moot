import { once } from 'node:events';
import { request } from 'node:http';
import { Miniflare as Local } from 'miniflare';

// App fixtures must never fall back to workerd's network, even after a sender is enabled.
const refused = { type: 'fetcher', handler: () => new Response(null, { status: 403 }) };
export function isolated(worker) {
  return { ...worker, dev: { ...worker.dev, outboundService: worker.dev?.outboundService ?? refused } };
}

// moot refuses what is too large before it has read all of it, and then workerd ends the connection. Miniflare's client can
// have given that connection to the next request already, which then fails: 4 of 4000. So a large body has a connection of its own.
export class Miniflare extends Local {
  constructor(options) {
    super(options);
    const shared = this.dispatchFetch;
    this.dispatchFetch = async (url, init, ...rest) => {
      const body = init?.body, large = (typeof body === 'string' || ArrayBuffer.isView(body)) && body.length > 128 * 1024;
      if (!large) return shared(url, init, ...rest);
      const headers = Object.fromEntries(new Headers(init.headers));
      if (typeof body === 'string') headers['content-type'] ??= 'text/plain;charset=UTF-8'; // as fetch does
      const sent = request(await this.ready, { agent: false, method: init.method,
        headers: { ...headers, 'content-length': Buffer.byteLength(body), 'mf-original-url': String(url), 'mf-disable-pretty-error': 'true' } });
      sent.end(body);
      const [answer] = await once(sent, 'response');
      sent.on('error', () => {}); // the rest of the body, after the answer
      const said = new Headers();
      for (let i = 0; i < answer.rawHeaders.length; i += 2) said.append(answer.rawHeaders[i], answer.rawHeaders[i + 1]);
      return new Response(Buffer.concat(await answer.toArray()), { status: answer.statusCode, headers: said });
    };
  }
}
