# Nobody has signed in with a real login provider yet

**Found in** M5-10.

Signing in with a login provider is tested against two made-up ones, in Rust and in the browser. Nobody has tried it with Google, Microsoft, Keycloak or Authentik:
[the reference](../../docs/references/login-provider.md) says what is not known, such as whether Google sends `auth_time`.

**Do:** with an account at one of them, follow [the steps](../../docs/design/release.md#a-login-provider): join, sign out and in, connect, disconnect, and add a device after
more than 10 minutes. Write down in the reference what each one does.
