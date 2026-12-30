// Local checks only. No requests leave this fixture, even on a redirect.
import { check_provider } from './moot_cloudflare.js';

const issuer = 'https://id.example', back = 'https://moot.example/oidc/callback';
const text = s => new TextEncoder().encode(s);
const base64 = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes)))
  .replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
const encoded = value => base64(text(JSON.stringify(value)));
const reply = (body, status = 200) => JSON.stringify([status, JSON.stringify(body)]);
const valid = s => /^[A-Za-z0-9_-]{43}$/.test(s);

async function sign(pair, claims, corrupt = false) {
  const jwt = `${encoded({ alg: 'ES256', kid: '1' })}.${encoded(claims)}`;
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, pair.privateKey, text(jwt)));
  if (corrupt) signature[0] ^= 1;
  return `${jwt}.${base64(signature)}`;
}

export async function provider() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const jwk = { ...await crypto.subtle.exportKey('jwk', pair.publicKey), alg: 'ES256', kid: '1', use: 'sig' };
  for (const [test, expected, calls = 3] of [
    ['basic', 'verified'], ['post', 'verified'], ['redirect', 'status', 1], ['discovery', 'wrong_issuer', 1],
    ['state', 'attempt', 2], ['callback', 'wrong_issuer', 2], ['no code', 'no_code', 2], ['deny', 'cancelled', 2],
    ['issuer', 'wrong_issuer'], ['audience', 'wrong_audience'], ['extra audience', 'wrong_audience'],
    ['expired', 'expired'], ['signature', 'bad_signature'], ['nonce', 'wrong_nonce'], ['no nonce', 'wrong_nonce'],
    ['empty', 'wrong_subject'], ['long', 'wrong_subject'], ['no token', 'missing'], ['grant', 'invalid_grant'],
  ]) {
    let asked, count = 0;
    function browser(url) {
      const p = Object.fromEntries(new URL(url).searchParams);
      if (!url.startsWith(`${issuer}/authorize?tenant=1&`) || p.client_id !== 'moot' || p.scope !== 'openid'
        || p.response_type !== 'code' || p.redirect_uri !== back || p.code_challenge_method !== 'S256'
        || ![p.state, p.nonce, p.code_challenge].every(valid) || p.prompt !== 'login' || p.max_age !== '0'
        || !JSON.parse(p.claims).id_token.auth_time.essential) throw Error('authorization');
      asked = p;
      return JSON.stringify({ state: test === 'state' ? 'unknown' : p.state, iss: test === 'callback' ? issuer + '/' : issuer,
        code: test === 'no code' ? undefined : 'test-code', error: test === 'deny' ? 'access_denied' : undefined });
    }
    async function answer(method, url, authorization, body) {
      count++;
      if (method === 'GET' && !authorization && !body) {
        if (url === `${issuer}/.well-known/openid-configuration`) {
          if (test === 'redirect') return reply({}, 302);
          return reply({ issuer: test === 'discovery' ? issuer + '/' : issuer,
            authorization_endpoint: `${issuer}/authorize?tenant=1`, token_endpoint: `${issuer}/token`, jwks_uri: `${issuer}/keys`,
            response_types_supported: ['code'], subject_types_supported: ['public'], id_token_signing_alg_values_supported: ['ES256'],
            token_endpoint_auth_methods_supported: test === 'post' ? ['client_secret_post'] : ['client_secret_post', 'client_secret_basic'] });
        }
        if (url === `${issuer}/keys`) return reply({ keys: [jwk] });
      }
      if (method !== 'POST' || url !== `${issuer}/token`) throw Error('destination');
      const p = Object.fromEntries(new URLSearchParams(body));
      const client = test === 'post' ? !authorization && p.client_id === 'moot' && p.client_secret === 'not-a-real-secret'
        : authorization === `Basic ${btoa('moot:not-a-real-secret')}` && !p.client_secret;
      if (!client || p.code !== 'test-code' || p.grant_type !== 'authorization_code' || p.redirect_uri !== back
        || !valid(p.code_verifier) || base64(await crypto.subtle.digest('SHA-256', text(p.code_verifier))) !== asked.code_challenge) {
        throw Error('exchange');
      }
      if (test === 'grant') return reply({ error: 'invalid_grant' }, 400);
      const now = Math.floor(Date.now() / 1000);
      const claims = { iss: issuer, sub: '7', aud: 'moot', iat: now, exp: now + 60, auth_time: 123, nonce: asked.nonce };
      if (test === 'issuer') claims.iss += '/';
      if (test === 'audience') claims.aud = 'other';
      if (test === 'extra audience') claims.aud = ['moot', 'other'];
      if (test === 'nonce') claims.nonce = 'wrong';
      if (test === 'no nonce') delete claims.nonce;
      if (test === 'empty') claims.sub = '';
      if (test === 'long') claims.sub = 'x'.repeat(256);
      const id_token = test === 'no token' ? undefined : await sign(pair, claims, test === 'signature');
      return reply({ access_token: 'nothing', token_type: 'Bearer', id_token });
    }
    const result = await check_provider(browser, answer, test === 'expired');
    if (result !== expected || count !== calls) return `${test}: ${result}, ${count} calls`;
  }
  return true;
}

// A private Fetch replacement for CheckServer and the Miniflare outbound interceptor.
export class TestProvider {
  calls = [];
  codes = new Map();
  aborted = false;
  constructor(fault) { this.fault = fault; }

  authorize(url, test, subject, op) {
    const p = Object.fromEntries(new URL(url).searchParams);
    if (!url.startsWith(`${issuer}/authorize?tenant=1&`) || p.client_id !== 'moot' || p.scope !== 'openid'
      || p.response_type !== 'code' || p.redirect_uri !== back || p.code_challenge_method !== 'S256'
      || ![p.state, p.nonce, p.code_challenge].every(valid)) throw Error('authorization');
    const login = op === 'provider.start' || op === 'provider.again';
    const claims = op === 'provider.again' ? '{"id_token":{"auth_time":{"essential":true}}}' : undefined;
    if (p.prompt !== (login ? 'login' : undefined) || p.max_age !== (login ? '0' : undefined) || p.claims !== claims) {
      throw Error('Unexpected provider proof request');
    }
    const code = crypto.randomUUID();
    this.codes.set(code, { ...p, test, subject });
    return '/oidc/callback?' + new URLSearchParams({ state: p.state, code, iss: issuer });
  }

  pause() {
    return new Promise(resolve => { this.resume = () => { this.resume = null; resolve(); }; });
  }

  fetch = request => {
    if (request.redirect !== 'manual') throw Error('redirect mode');
    return this.answer(request);
  };

  // Miniflare reconstructs the request after the loopback hop; redirect mode isn't a wire header.
  async answer(request) {
    const { method, url, headers, signal } = request;
    this.calls.push(new URL(url).pathname);
    if (headers.has('cookie') || headers.has('origin') || headers.has('referer')
      || headers.has('cf-connecting-ip') || headers.has('user-agent')) throw Error('browser headers');
    const redirect = () => Response.redirect('https://elsewhere.example/', 302);
    if (method === 'GET' && request.body === null && !headers.has('authorization')) {
      if (url === `${issuer}/.well-known/openid-configuration`) {
        if (this.fault === 'pause-discovery') await this.pause();
        if (this.fault === 'redirect') return redirect();
        if (this.fault === 'exception') throw Error('not-a-real-secret');
        if (this.fault === 'headers') return { get headers() { throw Error('not-a-real-secret'); } };
        if (this.fault === 'timeout') return new Response(new ReadableStream({ start: c => {
          c.enqueue(text('{'));
          signal.addEventListener('abort', () => { this.aborted = true; c.error(Error('aborted')); });
        } }));
        const endpoint = path => `${this.fault === `http-${path}` ? 'http://id.example' : issuer}/${path}`;
        const document = { issuer: this.fault === 'issuer' ? issuer + '/' : issuer,
          authorization_endpoint: endpoint('authorize') + '?tenant=1', token_endpoint: endpoint('token'), jwks_uri: endpoint('keys'),
          response_types_supported: ['code'], subject_types_supported: ['public'], id_token_signing_alg_values_supported: ['ES256'] };
        if (this.fault === 'length') return Response.json(document, { headers: { 'content-length': '1048577' } });
        // Both chunks together exceed the limit by one byte. The complete document would otherwise be valid.
        if (this.fault === 'oversized') return new Response(new ReadableStream({ start(c) {
          c.enqueue(text(JSON.stringify(document).padEnd(1024 * 1024))); c.enqueue(text(' ')); c.close();
        } }), { headers: { 'content-type': 'application/json' } });
        return Response.json(document);
      }
      if (url === `${issuer}/keys`) {
        if (this.fault === 'redirect-keys') return redirect();
        this.pair ??= await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
        const publicKey = await crypto.subtle.exportKey('jwk', this.pair.publicKey);
        return Response.json({ keys: [{ ...publicKey, alg: 'ES256', kid: '1', use: 'sig' }] });
      }
    }
    if (method !== 'POST' || url !== `${issuer}/token` || headers.get('authorization') !== `Basic ${btoa('moot:not-a-real-secret')}`
      || headers.get('content-type') !== 'application/x-www-form-urlencoded') throw Error('unexpected request');
    const p = Object.fromEntries(new URLSearchParams(await request.text()));
    const asked = this.codes.get(p.code);
    this.codes.delete(p.code);
    if (!asked || Object.keys(p).sort().join() !== 'code,code_verifier,grant_type,redirect_uri' || p.grant_type !== 'authorization_code' || p.redirect_uri !== back || !valid(p.code_verifier)
      || base64(await crypto.subtle.digest('SHA-256', text(p.code_verifier))) !== asked.code_challenge) {
      return Response.json({ error: 'invalid_grant' }, { status: 400 });
    }
    if (asked.test === 'redirect') return redirect();
    if (asked.test === 'pause') await this.pause();
    const now = Math.floor(Date.now() / 1000);
    const claims = { iss: issuer, sub: asked.subject ?? (asked.test === 'unknown' ? '8' : '7'), aud: 'moot', iat: now, exp: now + 60,
      nonce: asked.nonce, auth_time: asked.test === 'missing' ? undefined : now };
    if (asked.test === 'old') claims.auth_time -= 660;
    if (asked.test === 'ahead') claims.auth_time += 86400;
    const id_token = await sign(this.pair, claims, asked.test === 'signature');
    return Response.json({ access_token: 'nothing', token_type: 'Bearer', id_token });
  }
}
