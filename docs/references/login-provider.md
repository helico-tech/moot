# A login provider

How moot uses `openidconnect`, and what providers do. In `crates/moot-server/src/`, `oidc.rs` holds the shared protocol and
`provider.rs` the native HTTP client and sign-in flow. The measurements below are from 27 December 2026, with the small
provider of `tests/it/provider.rs`. What did not run is under
[not checked](#not-checked). The rules are in the [contract](../design/contract.md#a-login-provider); why it is so, in
[ADR 0006](../adr/0006-login-provider.md).

## The library

`openidconnect` 4.1.0. Licence MIT. It stands on `oauth2` 5 and has no HTTP client of its own when the default features are off.

```toml
openidconnect = { version = "4.1.0", default-features = false }
```

| What | Measured |
|---|---|
| Crates that moot's lock file does not have yet | 30, most of them small parts of an older RustCrypto family. `jsonwebtoken`, which only reads a token, would be 5 |
| Two versions of one crate | `rsa` 0.9 beside 0.10, `sha2` 0.10 beside 0.11, `signature` 2 beside 3, `rand` 0.8 |
| OpenSSL | none |
| Release binary of `moot` with it, on this Mac, stripped and with the web app inside | 17.4 MB. The budget is 20 MB. What the library alone adds was not measured. With all of 0.7.0 it was 20.3 MB, and 15.6 MB once `lto = "fat"` and `codegen-units = 1` were set |

| Feature | Take it |
|---|---|
| `reqwest` (default) | no: it brings an older `reqwest` than ours |
| `accept-rfc3339-timestamps`, `accept-string-booleans` | no: they are for claims that moot does not read |

## Asking with our own client

The library takes anything that implements `AsyncHttpClient`. A closure works in a small program. In a handler of axum it does not:
the future is then "not general enough" to be `Send`. A type of our own is:

```rust
#[derive(Clone)]
struct Http(reqwest::Client);

impl<'a> AsyncHttpClient<'a> for Http {
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, io::Error>> + Send + 'a>>;
    fn call(&'a self, request: HttpRequest) -> Self::Future { Box::pin(self.send(request)) }
}
```

`HttpRequest` becomes a `reqwest::Request` with `try_into()`. The client must not follow redirects, which the documentation of the
library asks for too. The limits are ours: 10 seconds, 1 MB, and HTTPS only when the issuer has it.

## There and back

```rust
let known = CoreProviderMetadata::discover_async(issuer, &http).await?;          // and the keys, in a second request
let client = CoreClient::from_provider_metadata(known, id, Some(secret)).set_redirect_uri(back);

let challenge = PkceCodeChallenge::from_code_verifier_sha256(&verifier);         // verifier: 32 random bytes in base64url
let (url, _, _) = client
    .authorize_url(CoreAuthenticationFlow::AuthorizationCode, || CsrfToken::new(state), || nonce)
    .set_pkce_challenge(challenge)
    .url();                                                                      // scope `openid`, by itself

let answer = client.exchange_code(AuthorizationCode::new(code))?.set_pkce_verifier(verifier).request_async(&http).await?;
let token = answer.extra_fields().id_token().ok_or("no ID token")?;
let claims = token.claims(&client.id_token_verifier().set_time_fn(now), &nonce)?;
(claims.subject(), claims.auth_time())
```

- **The state is ours to check.** The library gives it to the address and never sees it again. In moot it is the key of the attempt.
- **The issuer in the document must be the one that was asked**, to the letter. A `/` at the end counts. Google has
  none.
- **`set_time_fn`** has the clock of the server, which stands still in tests.
- The client's secret goes in the header (`client_secret_basic`). The library does not look at what the document says: moot sends it
  in the body when the document has only `client_secret_post`.
- An address that the document names keeps its own query (`/authorize?tenant=1`).
- The errors of parsing have a part of the answer in them. They must not go to the log.

## What an answer that is wrong gives

| The answer | The library |
|---|---|
| another nonce, or none | `InvalidNonce` |
| another `iss` in the ID token | `InvalidIssuer` |
| another `aud`, or one more beside ours | `InvalidAudience` |
| `exp` has passed | `Expired`. It gives no grace: clocks have to be right |
| signed with another key; the algorithm `none` or `HS256`; a `kid` that is not among the keys | `SignatureVerification` |
| no ID token | nothing: `id_token()` is `None` |
| a subject that is empty, or longer than 255 characters | nothing: it takes it. moot looks |
| another `iss` beside the code (RFC 9207) | nothing: it never sees it. moot looks |
| a document of another issuer | `DiscoveryError::Validation` |
| 500, a redirect, no JSON | `DiscoveryError::Response`, `Parse` |

## When somebody signed in

`auth_time` in the ID token says when the provider last asked who they are. Without it a click through a browser that is signed in there
would do for what needs a fresh session.

| Provider | What it does, as of 27 December 2026 |
|---|---|
| the standard | with `max_age` in the request `auth_time` is required in the answer |
| Google | its document does not have `auth_time` among the claims. Its pages say: only with the `claims` parameter, and after the host has switched it on in the settings of the client. They do not speak of `max_age`. `prompt=login` is taken, `prompt=nonsense` is refused |
| Microsoft | an optional claim: the host adds it to the ID token in the settings of the app |

So `provider.again` sends all three: `prompt=login`, `max_age=0` and `claims={"id_token":{"auth_time":{"essential":true}}}`.
Google's document, beside that: `RS256`, `client_secret_post` and `client_secret_basic`, and `iss` beside the code.

## Tests

The provider of the Rust tests signs ES256 with `p256`, which `web-push-native` has already. Its key goes out as a JWK
(`kty`, `crv`, `x`, `y`, `kid`, `alg`). The one of the browser's tests, `e2e/provider.ts`, signs RS256 with Node's own `crypto`, and
its page is at `moot.test`, so that coming back is from another site and only `SameSite=Lax` cookies come along.

`just test-cloudflare` runs the same Rust verifier in local workerd. `scripts/check-provider.mjs` answers discovery, key and token
requests in memory and signs with a fresh ES256 key. The expiry check advances only the time passed to `set_time_fn`.

`scripts/check-provider-browser.mjs` also sends the sign-in step and both GETs to the local Worker. Only its test Server supplies
settings and an in-memory replacement for Fetch. The Worker sends fresh HTTPS requests, refuses redirects and limits each answer
to 1 MiB and 10 seconds, including the body. The browser's two attempts are bound to the site, tie cookie and any current session.
While the provider answers, the Server can handle other calls. Before opening a session it checks the original session secret again
and looks up the issuer and subject in the same transaction. The test signs out during an exchange to check that sign-out wins.

With an invite, a connected person signs in and chooses whether to join. A new person registers through the same checks as with a
passkey. The test interrupts the handoff on either side of the workspace write, restarts the Server and signs in again. It checks
that a retry uses the invitation only once.

The local Worker also checks connecting, disconnecting and signing in again. It checks the session and any pending approval
again after the provider answers. A new proof belongs to just one question in one session. `scripts/check-login.mjs` uses
Chromium and a virtual passkey for a program's requests to connect and disconnect. There is no deployment setting or live
provider in these checks.

### Worker Fetch and HTTPS identity

**The default Worker still refuses a configured provider.** A server without one works as before. The Server
constructor supplies no transport and the default Wasm rejects even an injected one. A missing transport must not
silently turn off sign-in.

The issuer chooses the discovery host. The document can name other hosts for the signing keys and the token exchange.
An exact issuer match does not authenticate the document or its keys. The token request carries the client secret, so
checking a response after sending it is too late. The authorization redirect goes to the browser, not through Fetch.

[Workers error 526](https://developers.cloudflare.com/support/troubleshooting/http-status-codes/cloudflare-5xx-errors/error-526/#error-526-in-the-workers-context)
documents [Full (strict)](https://developers.cloudflare.com/ssl/origin-configuration/ssl-modes/full-strict/) for hosts
outside the zone that Cloudflare does not proxy. That is not evidence for every route above. In
`@cloudflare/workers-types` 5.20261217.1 neither `RequestInit` nor `RequestInitCfProperties` offers a way to require
that class of route or strict certificate and hostname checks on every call. Accepting Cloudflare's network isolation,
proxy and connection reuse does not settle HTTPS identity. Before enabling the provider, establish that guarantee for
all three server calls or enforce a documented, approved set of routes before sending anything.

With the [local Worker tools and packages](worker.md#local-check) installed, run `sh scripts/check-default-provider.sh`.
It builds both Wasm variants and checks the refusal above. Only the checks build completes a signed sign-in through
Fetch. Miniflare intercepts the requests on loopback and blocks unexpected ones. The test covers all three server
calls, redirects, non-HTTPS destinations, a wrong issuer, an oversized answer and a stalled body. It tests no TLS
handshake, certificate or hosted route.

## Not checked

- No provider of the world outside: nobody has signed in with Google, Microsoft, Keycloak or Authentik yet. For Google its
  document and its first page were looked at, without an account.
- Whether Google sends `auth_time` with the setting on.
- WebKit. The tests of this run in Chromium.
- The setting `https_only` of the native client that asks the provider: that a provider at `https://` which sends moot on to `http://` is refused.
