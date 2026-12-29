// Local RPC only. Never expose the test setup to a public request.
import { DurableObject } from 'cloudflare:workers';
import wasm from './moot_proof_bg.wasm';
import { initSync, Ceremony } from './moot_proof.js';

initSync({ module: wasm });

export class Server extends DurableObject {
  ceremony = new Ceremony(this.env.ORIGIN);

  register() {
    if (this.ctx.storage.kv.get('owner')) throw Error('Already registered');
    return this.ceremony.register();
  }
  finishRegistration(answer) {
    if (this.ctx.storage.kv.get('owner')) throw Error('Already registered');
    this.ctx.storage.kv.put('owner', this.ceremony.finish_registration(answer));
  }
  signIn() {
    return this.ceremony.sign_in();
  }
  finishSignIn(answer) {
    const stored = this.ctx.storage.kv.get('owner');
    this.ctx.storage.kv.put('owner', this.ceremony.finish_sign_in(answer, stored));
  }
}

export default { fetch: () => new Response(null, { status: 404 }) };
