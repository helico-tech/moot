# Passkeys

How moot uses `webauthn-rs` and what a browser gives. The Rust below is cut from a small program that was compiled and run on
26 December 2026 with Rust 1.100.1 on macOS 27.3, with an authenticator written in software. What did not run is under
[not checked](#not-checked). The rules are in the [contract](../design/contract.md#passkeys); why it is so, in
[ADR 0004](../adr/0004-passkeys.md).

## The library

`webauthn-rs` 0.6.3 (10 December 2026) is the newest release. Licence MPL-2.0, like the parts it is made of (`webauthn-rs-core`,
`webauthn-rs-proto`, `webauthn-attestation-ca`, `crypto-glue`). It asks for Rust 1.89.

```toml
webauthn-rs = { version = "0.6.3", default-features = false, features = ["conditional-ui"] }
webauthn-rs-proto = "0.6.3"   # for ResidentKeyRequirement, which webauthn-rs does not pass on
```

| What | Measured |
|---|---|
| OpenSSL | gone since 0.6: all cryptography is Rust, nothing is linked |
| Crates that moot's lock file does not have yet | 56, some for other systems only, most of them small parts of the RustCrypto family. `argon2` stays in the lock file: `crypto-glue` names it. moot itself no longer uses it |
| Two versions of one crate | `base64` 0.21 beside ours, `thiserror` 1 beside 2 |
| Release build of the small program from nothing, on 18 cores | 11 s (76 s of processor time) |
| Release binary of the small program | 2.8 MB, with nothing stripped |
| What it adds to the release binary of `moot`, on this Mac and stripped | 1.9 MB: from 12.9 to 14.8 MB without the web app inside, together with the code of moot that uses it (M2.5-02). The budget is 20 MB |

| Feature | Take it |
|---|---|
| `attestation` (default) | no: moot does not ask who made the authenticator |
| `conditional-ui` | yes: signing in without a handle (discoverable credentials) is behind it |
| `danger-*` | no. So a state cannot be written to a database: it lives in memory |
| `resident-key-support` | no: it is for attested keys only |

## Making a passkey

```rust
let w = WebauthnBuilder::new(host, &origin)?.rp_name("moot").build()?;   // host = origin.host_str()
let (mut options, state) = w.start_passkey_registration(uuid, handle, name, Some(ids_they_have))?;

// The library asks for a key that signs in only after a handle was typed. We want one that a browser finds by itself.
if let Some(want) = &mut options.public_key.authenticator_selection {
    want.resident_key = Some(ResidentKeyRequirement::Required);
    want.require_resident_key = true;
}
options.public_key.extensions = None;

let passkey: Passkey = w.finish_passkey_registration(&answer, &state)?;  // answer: RegisterPublicKeyCredential
let row = serde_json::to_string(&passkey)?;                              // 555 bytes for a P-256 key
```

- `userVerification` is `required` in what it sends, and an answer without it is `UserNotVerified`.
- It does not know the other passkeys. A credential id that is in the database already must be refused by us (a unique index).
- `transports` with a name that it does not know is read without an error.

## Signing in

```rust
let (mut options, state) = w.start_discoverable_authentication()?;
options.mediation = None;                    // it says `conditional`: that is autofill in a field, and we have a button
options.public_key.extensions = None;

let (uuid, credential_id) = w.identify_discoverable_authentication(&answer)?;   // answer: PublicKeyCredential
// Load the passkey with this id, and check that its account has this uuid.
let result = w.finish_discoverable_authentication_v2(&answer, state, &passkey)?;
if passkey.update_credential(&result) == Some(true) { /* store it again */ }
```

The first `finish_discoverable_authentication` is deprecated: use `_v2`.

What each fault gave:

| Case | Answer |
|---|---|
| made or used without user verification | `UserNotVerified` |
| the answer is from another origin, or another port | `InvalidRPOrigin` |
| an old answer to a new challenge | `MismatchedChallenge` |
| no user handle in the answer | `InvalidUserUniqueId` |

## Which addresses

`WebauthnBuilder::new` with an IP address is `Configuration`, for 127.0.0.1, `[::1]` and 192.168.1.5 alike. `localhost` and a
name work, with any port and over http or https: that plain HTTP on a name is no good is the browser's rule, so we check it.

The [standard](https://www.w3.org/TR/webauthn-3/) has the same: the host must be a domain name, "only the domain format of host is
allowed here", and `http://localhost:8000` is its own example of an origin that is fine. The scope of a passkey (its "RP ID") is
the host name, without scheme and port. So a passkey for `localhost` works at every port, and none works after the host name
changes.

A user id is 1 to 64 bytes and must not say who it is: moot uses 16 random bytes.

## In the browser

```ts
const options = PublicKeyCredential.parseCreationOptionsFromJSON(start.options.publicKey);
const made = await navigator.credentials.create({ publicKey: options });
await call("passkey.finish", { attempt: start.attempt, credential: (made as PublicKeyCredential).toJSON() });
```

`parseRequestOptionsFromJSON` and `navigator.credentials.get` do the same for signing in. No library is needed: these are in
Chrome 129, Safari 18.4 and Firefox 119, and in TypeScript's own types (MDN's data, 26 December 2026). An older browser cannot
sign in.

| The promise fails with | When |
|---|---|
| `NotAllowedError` | the person closed the window, waited too long, or has no passkey for this host. The browser does not say which |
| `InvalidStateError` | making one: this device has a passkey of `excludeCredentials` already |
| `SecurityError` | the host is an IP address, or not the one in the options |

`window.PublicKeyCredential` is not there on plain HTTP, except on localhost. `window.isSecureContext` says which of the two it
is.

## Tests

**Rust.** An authenticator in software is about 40 lines with `p256`, which `moot-server` has: 37 bytes of authenticator data (the
SHA-256 of the host, the flags, a counter), for a new key its id and its public point as CBOR, and an ES256 signature over that
and the SHA-256 of the client data. Flags `0x5d` for a new passkey, `0x1d` for a use, `0x19` without user verification.

**Chromium** has one in its debugging protocol. The names are from the types of Playwright 1.66:

```ts
const cdp = await context.newCDPSession(page);
await cdp.send("WebAuthn.enable");
await cdp.send("WebAuthn.addVirtualAuthenticator", { options: {
  protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true,
  automaticPresenceSimulation: true,
} });
```

`WebAuthn.setUserVerified` turns the finger or the PIN off, for the test of a refusal. It belongs to one page: a second tab needs
its own.

Playwright 1.66 also has `context.credentials`, for every browser. It puts functions of its own in the place of
`navigator.credentials`, so it does not test the browser's rules about addresses. moot does not use it: a sign-in link does the
same for a test that only needs somebody.

## Not checked

| What | Why it matters |
|---|---|
| A real authenticator (Touch ID, a phone by QR code, a security key) | the tests have one in software only |
| `context.credentials` in WebKit | read in the types only |
| Linux, musl | all of it is Rust, so no surprise is expected |
| Firefox with a passkey on every system | moot tests Chromium and WebKit |

## Seen in Chromium

With its virtual authenticator, from M2.5-03 (`e2e/passkey.ts`):

- `setUserVerified(false)` refuses at once, with `NotAllowedError`, for making a passkey and for using one.
- `addCredential` takes a passkey that `node:crypto` made. `backupEligibility` has to be what it was at the start, and
  `signCount` may not be lower than what the server saw last; else webauthn-rs refuses it.
- A user id of another length than 16 bytes is refused before moot can look the passkey up ("Invalid UserID").
- `http://localhost` and `http://moot.localhost` are both secure to the browser. `127.0.0.1` is too, but no passkey works
  there: an address is no name.
