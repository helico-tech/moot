// Imported only by local workerd. No requests leave this fixture, even on a redirect.
import { check_provider } from './moot_cloudflare.js';

const issuer = 'https://id.example', back = 'https://moot.example/oidc/callback';
const text = s => new TextEncoder().encode(s);
const base64 = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes)))
  .replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
const encoded = value => base64(text(JSON.stringify(value)));
const reply = (body, status = 200) => JSON.stringify([status, JSON.stringify(body)]);
const valid = s => /^[A-Za-z0-9_-]{43}$/.test(s);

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
      const jwt = `${encoded({ alg: 'ES256', kid: '1' })}.${encoded(claims)}`;
      const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, pair.privateKey, text(jwt)));
      if (test === 'signature') signature[0] ^= 1;
      return reply({ access_token: 'nothing', token_type: 'Bearer', id_token: test === 'no token' ? undefined : `${jwt}.${base64(signature)}` });
    }
    const result = await check_provider(browser, answer, test === 'expired');
    if (result !== expected || count !== calls) return `${test}: ${result}, ${count} calls`;
  }
  return true;
}
