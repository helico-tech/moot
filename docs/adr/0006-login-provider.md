# ADR 0006: a login provider beside passkeys, and openidconnect

Status: accepted, 27 December 2026

## Context

Some teams have accounts somewhere already: at Google, at Microsoft, in a Keycloak or an Authentik of their own. Their host wants
to let people in with those. [ADR 0004](0004-passkeys.md) left room for one such provider beside passkeys (M5-10), and the
[vision](../vision.md) allows one per server, off unless the host sets it up.

The protocol is OpenID Connect. Its easy half is two redirects. The other half is a signed answer with a list of checks that are
easy to forget: the issuer, the audience, the algorithm, the key, the time, the nonce.

## Decision

- **One OpenID Connect provider per server**, from four variables. The authorization code flow with PKCE, `state` and `nonce`,
  and only the scope `openid`: moot asks for no name, no address and no picture, so it cannot use them by mistake.
- **Who somebody is, is the issuer and the subject**, in the two columns that `accounts` has since 0.4.0. An email address can go to
  somebody else, and some providers let people type any.
- **It lets nobody in by itself.** An account at the provider is no invite. Whoever has no account here needs a link, as before.
- **A passkey stays the stronger one.** Whoever has one that counts at this server shows that before their account is handed to
  somebody. Whoever has none shows the provider again, and the provider has to say when it last asked them who they are
  (`auth_time`): a click through a browser that is signed in there is not enough.
- **`moot-server` depends on `openidconnect` 4.1**, without its default features. moot's own `reqwest` does the asking. Checked
  notes: [login-provider.md](../references/login-provider.md).

Not chosen:

- **`jsonwebtoken`, and the rest by hand.** It adds 5 crates in place of 30. But it reads and checks a token, no more: the discovery
  document, the keys and which one fits, the nonce, PKCE and the exchange would be ours to write and to keep right. This is the
  door of the server.
- **`openid`.** It brings an HTTP client of its own and more opinions than we need, and fewer people use it.
- **`oauth2` alone.** It has no ID token, so it cannot say who somebody is.
- **A proxy that signs in** (oauth2-proxy, Cloudflare Access) and a header that moot believes. One forgotten rule in it and anybody
  is anybody.

## What follows

- 30 more crates in the lock file, most of them older versions of the RustCrypto family beside those we have (`rsa` 0.9 beside
  0.10, `sha2` 0.10, `signature` 2, `rand` 0.8). They go when the library moves on. `rsa` 0.9 has an open advisory about the time that *private*
  keys take (RUSTSEC-2023-0071). moot has no RSA key: it only checks signatures.
- The server talks to the provider: when it starts to sign somebody in, and when it exchanges the code. It starts without it, and
  passkeys work when the provider is down.
- `/oidc/start` and `/oidc/callback` are routes and not operations: a browser is sent there.
- Whoever leaves the provider is not signed out here. moot hears nothing of it. The page for a host says what to do.
- With a provider that does not say when somebody signed in, such as Google without its setting for it, people make a passkey in the
  first ten minutes after they join, or need a sign-in link to make one later.
