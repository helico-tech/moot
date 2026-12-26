# ADR 0004: passkeys in place of passwords, and webauthn-rs

Status: accepted, 26 December 2026

## Context

moot had a handle and a password, and no mail server to send a reset with. A password can be guessed, reused and phished, and an
account now opens every workspace of the server. The owner decided: no passwords at all. moot was not in use yet, so nothing has
to keep working.

## Decision

- **A passkey is the way to sign in**: WebAuthn with user verification required (a finger, a face or a PIN) and a discoverable
  credential, so there is no handle to type. It is two factors in one: the device, and what unlocks it. There is nothing to guess
  and nothing to steal from the server.
- **A sign-in link** is the one way back and the way to a second device. It works once, for one hour. The person makes one
  in settings; a server admin makes one for somebody who lost everything; `moot sign-in-link <handle>` makes one on the server.
- An admin of a workspace cannot make one: the account may be in other workspaces too.
- What hands over an account (a new passkey, a sign-in link, making a server admin), and an access token, which outlives the
  session, need a passkey used in the last 10 minutes, so an unlocked laptop is not enough. Each use gives the session a new
  secret, so a copied cookie is not enough either.
- **`moot-server` depends on `webauthn-rs` 0.6**, without its default features and with `conditional-ui`, and on
  `webauthn-rs-proto` for one type of its options. Checked notes: [passkeys.md](../references/passkeys.md). moot's own use of
  `argon2` goes. `rpassword` stays: `moot login` asks for a token with it, without showing it. The browser needs no library.

Not chosen:

- **Passwords beside passkeys.** The weaker of two ways in is the lock that counts, and both have to be built, explained and
  tested.
- **A login provider only.** Then moot needs an account at a third party before it starts, and "no other service" is gone. One
  provider beside passkeys comes later as an option (M5-10): the `accounts` table has its two columns.
- **Codes from an app (TOTP).** A second factor for a password that is no longer there.
- **Writing WebAuthn ourselves.** CBOR, COSE keys and a list of checks that are easy to forget.
- **webauthn-rs 0.5.** It links OpenSSL.

## What follows

- Browsers allow passkeys on HTTPS and on `http://localhost`, never on an IP address. So a server that others use needs a name and
  HTTPS from the first day. The promise of 0.2.0 that everything works over plain HTTP in an office is gone. moot says so where
  somebody runs into it.
- A passkey belongs to a host name. A server that gets another name keeps its data, but everybody needs a sign-in link once.
  The host starts with `moot sign-in-link`.
- A server signs people in at one name, that of `MOOT_URL`, and at its own port of `localhost`. What a request says about its
  address is not believed.
- Whoever loses all devices needs a server admin, or the person at the server.
- A script or a test has no authenticator. Programs use a token made in the browser; tests use a sign-in link, or an authenticator
  in software.
- The demo has no accounts to protect: its sign-in page lets one in as somebody of the made-up team. That operation exists for
  `serve --demo` only.
- About 55 more crates in the lock file. `webauthn-rs`, its own parts and `crypto-glue` are MPL-2.0: moot uses them unchanged, and
  says in the README where their source is. moot's own licence stays.
- An old browser (before Chrome 129, Safari 18.4, Firefox 119) cannot sign in.
