import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';
import { chromium } from 'playwright';

const origin = 'http://localhost:8484';
const modules = {};
for (const file of ['worker.mjs', 'moot_proof.js', 'moot_proof_bg.wasm']) {
  const wasm = file.endsWith('.wasm');
  modules[file] = { type: wasm ? 'wasm' : 'esm', contents: readFileSync(file, wasm ? null : 'utf8') };
}
const config = {
  name: 'passkeys', compatibilityDate: '2026-12-17',
  manifest: { mainModule: 'worker.mjs', modules },
  exports: { Server: { type: 'durable-object', storage: 'sqlite' } },
  env: {
    SERVER: { type: 'durable-object', worker: 'passkeys', exportName: 'Server' },
    ORIGIN: { type: 'text', value: origin },
  },
};

async function run(state, test) {
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: state, workers: [{ config }] });
  try {
    const servers = await mf.getDurableObjectNamespace('SERVER');
    await test(servers.getByName('server'));
  } finally {
    await mf.dispose();
  }
}

const browser = await chromium.launch();
const state = mkdtempSync(join(tmpdir(), 'moot-ceremony-'));
try {
  const page = await browser.newPage();
  // Serve only empty documents, without contacting any local moot. Chromium owns all WebAuthn calls.
  await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: '<title>moot proof</title>' }));
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
    isUserVerified: true, automaticPresenceSimulation: true,
  } });
  await page.goto(origin);
  const sign = async server => page.evaluate(async input => {
    const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(JSON.parse(input).publicKey);
    return JSON.stringify((await navigator.credentials.get({ publicKey })).toJSON());
  }, await server.signIn());
  let interrupted;
  await run(state, async server => {
    const answer = await page.evaluate(async input => {
      const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(JSON.parse(input).publicKey);
      if (publicKey.authenticatorSelection.residentKey !== 'required') throw Error('Expected a discoverable passkey');
      return JSON.stringify((await navigator.credentials.create({ publicKey })).toJSON());
    }, await server.register());
    await server.finishRegistration(answer);
    console.log('PASS: Chromium registered a discoverable passkey in Rust');
    interrupted = await sign(server);
  });
  await run(state, async server => {
    await assert.rejects(async () => server.finishSignIn(interrupted), /No sign-in/);
    await assert.rejects(async () => server.register(), /Already registered/);
    console.log('PASS: restart kept the key, not the unfinished challenge');
    const answer = await sign(server);
    await server.finishSignIn(answer);
    await assert.rejects(async () => server.finishSignIn(answer), /No sign-in/);
    const superseded = await sign(server);
    await server.signIn();
    await assert.rejects(async () => server.finishSignIn(superseded), /another_challenge/);
    console.log('PASS: sign-in after workerd restart; consumed and mismatched challenges rejected');
    await page.goto('http://localhost:8485');
    const wrong = await sign(server);
    await assert.rejects(async () => server.finishSignIn(wrong), /another_address/);
    await page.goto(origin);
    await server.finishSignIn(await sign(server));
    console.log('PASS: same hostname, wrong port rejected; fresh sign-in at the configured origin works');
  });
} finally {
  await browser.close();
  rmSync(state, { recursive: true, force: true });
}
