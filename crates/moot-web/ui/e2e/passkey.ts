import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, type KeyObject, randomBytes, sign } from "node:crypto";
import type { Page } from "@playwright/test";
import type { Output } from "../src/api/client";

/* An authenticator in software, with what a browser adds: docs/references/passkeys.md, "Tests". The Rust one is passkey.rs. */

type Start = Output<"auth.start">;
type Options = { challenge: string; rp?: { id: string }; rpId?: string; user?: { id: string } };

const sha256 = (data: string | Buffer) => createHash("sha256").update(data).digest();
const base64 = (data: Buffer) => data.toString("base64url");
// The same in every process of a run: the team of the Worker is made in another one than the tests.
const began = Number(process.env.MOOT_E2E_BEGAN ??= String(Date.now()));
/** How often a key was used has to go up, in Chromium's authenticator too, which goes on from here. */
const uses = () => { const count = Buffer.alloc(4); count.writeUInt32BE(Date.now() - began + 1); return count; };

export class Passkey {
  readonly #id: Buffer;
  readonly #key: KeyObject;
  readonly #user: Buffer;
  readonly #host: string;

  private constructor(host: string, user: Buffer, id: Buffer = randomBytes(16), key = generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey) {
    this.#host = host;
    this.#user = user;
    this.#id = id;
    this.#key = key;
  }

  /** The same one again, from its `copy`. */
  static from({ credentialId, rpId, userHandle, privateKey }: ReturnType<Passkey["copy"]>) {
    const bytes = (text: string) => Buffer.from(text, "base64");
    return new Passkey(rpId, bytes(userHandle), bytes(credentialId), createPrivateKey({ key: bytes(privateKey), format: "der", type: "pkcs8" }));
  }

  /** Answers `….start` with a new one, in a browser that has `origin` open: what `….finish` takes. */
  static make({ attempt, options }: Start, origin: string) {
    const asked = options.publicKey as Options, key = new Passkey(asked.rp!.id, Buffer.from(asked.user!.id, "base64url")), { x, y } = createPublicKey(key.#key).export({ format: "jwk" });
    // CBOR: a P-256 key for ES256, and around it the answer without an attestation.
    const point = Buffer.concat([Buffer.from("a5010203262001215820", "hex"), Buffer.from(x!, "base64url"), Buffer.from("225820", "hex"), Buffer.from(y!, "base64url")]);
    const data = Buffer.concat([sha256(key.#host), Buffer.from([0x5d]), uses(), Buffer.alloc(16), Buffer.from([0, key.#id.length]), key.#id, point]);
    const object = Buffer.concat([Buffer.from("a363666d74646e6f6e656761747453746d74a068617574684461746159", "hex"), Buffer.from([data.length >> 8, data.length & 255]), data]);
    const response = { clientDataJSON: base64(key.#says("webauthn.create", asked, origin)), attestationObject: base64(object), transports: ["internal"] };
    return { key, input: { attempt, credential: key.#answer(response) } };
  }

  /** Answers `auth.start`. */
  show({ attempt, options }: Start, origin: string) {
    const says = this.#says("webauthn.get", options.publicKey as Options, origin), data = Buffer.concat([sha256(this.#host), Buffer.from([0x1d]), uses()]);
    const signature = sign("sha256", Buffer.concat([data, sha256(says)]), this.#key);
    return { attempt, credential: this.#answer({ clientDataJSON: base64(says), authenticatorData: base64(data), signature: base64(signature), userHandle: base64(this.#user) }) };
  }

  /** The same one for the authenticator of a browser. */
  copy() {
    return {
      credentialId: this.#id.toString("base64"), isResidentCredential: true, rpId: this.#host, userHandle: this.#user.toString("base64"), signCount: uses().readUInt32BE(),
      privateKey: this.#key.export({ format: "der", type: "pkcs8" }).toString("base64"), backupEligibility: true, backupState: true,
    };
  }

  #says(type: string, { challenge }: Options, origin: string) { return Buffer.from(JSON.stringify({ type, challenge, origin, crossOrigin: false })); }
  #answer(response: object) { return { id: base64(this.#id), rawId: base64(this.#id), type: "public-key", response, clientExtensionResults: {} }; }
}

/** Has a passkey for this address, and moot does not know it: from an older data folder, say. */
export const stranger = () => ({ passkey: Passkey.make({ attempt: "", options: { publicKey: { challenge: "", rp: { id: "localhost" }, user: { id: "c29tZWJvZHkgZWxzZSEhIQ" } } } }, "").key });

/** This server at another address, `https://chat.example.com` say, as with HTTPS in front of it and `MOOT_URL` set. Signed out. */
export const under = (page: Page, server: { url: string }, origin: string) => page.route(`${origin}/**`, async (route) => {
  const url = new URL(route.request().url());
  if (url.pathname.endsWith("/server.info")) return route.fulfill({ json: { version: "1", needs_setup: false, open_url: null, provider: null, demo: null } });
  // A file that a page fetches when it is idle can still be on its way when the test has ended.
  await page.request.fetch(server.url + url.pathname).then((response) => route.fulfill({ response })).catch((error) => { if (!/disposed|closed/.test(String(error))) throw error; });
});

/**
 * Gives this page an authenticator, as a computer that knows the finger of its owner has one, with the passkey of `whose` or with none.
 * Chromium only. Another tab needs its own.
 */
export async function passkeys(page: Page, whose?: { passkey?: Passkey }) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  const { authenticatorId } = await cdp.send("WebAuthn.addVirtualAuthenticator", { options: {
    protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true,
    defaultBackupEligibility: true, defaultBackupState: true,
  } });
  const has = (whose: { passkey?: Passkey }) => cdp.send("WebAuthn.addCredential", { authenticatorId, credential: whose.passkey!.copy() });
  if (whose) await has(whose);
  return {
    has,
    /** Takes the passkeys away. */
    forget: () => cdp.send("WebAuthn.clearCredentials", { authenticatorId }),
    /** It does not know the finger, or knows it again. */
    refuse: (yes = true) => cdp.send("WebAuthn.setUserVerified", { authenticatorId, isUserVerified: !yes }),
  };
}
