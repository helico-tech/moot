import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';

// The same software authenticator as crates/moot-server/tests/it/passkey.rs. An ephemeral
// P-256 credential, CBOR 'none' attestation, and an assertion over the actual Allow challenge.
export function authenticator(site) {
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const { x, y } = publicKey.export({ format: 'jwk' });
  const raw = randomBytes(16), id = raw.toString('base64url');
  const digest = data => createHash('sha256').update(data).digest();
  const concat = (...parts) => Buffer.concat(parts.map(p => Buffer.from(p)));
  let userHandle;
  return ({ attempt, options: { publicKey: options } }) => {
    const creating = !!options.user;
    const type = creating ? 'webauthn.create' : 'webauthn.get';
    const client = Buffer.from(JSON.stringify({ type, challenge: options.challenge, origin: site, crossOrigin: false }));
    const data = concat(digest(options.rp?.id ?? options.rpId), [creating ? 0x5d : 0x1d, 0, 0, 0, 0]);
    const response = { clientDataJSON: client.toString('base64url') };
    if (creating) {
      userHandle = options.user.id;
      const cose = concat([0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32], Buffer.from(x, 'base64url'),
        [0x22, 0x58, 32], Buffer.from(y, 'base64url'));
      const auth = concat(data, Buffer.alloc(16), [0, raw.length], raw, cose);
      response.attestationObject = concat([0xa3, 0x63], 'fmt', [0x64], 'none', [0x67], 'attStmt', [0xa0, 0x68],
        'authData', [0x59, 0, auth.length], auth).toString('base64url');
      response.transports = ['internal'];
    } else {
      response.userHandle = userHandle;
      response.authenticatorData = data.toString('base64url');
      response.signature = sign('sha256', concat(data, digest(client)), privateKey).toString('base64url');
    }
    return { attempt, credential: { type: 'public-key', id, rawId: id, response, clientExtensionResults: {} } };
  };
}
