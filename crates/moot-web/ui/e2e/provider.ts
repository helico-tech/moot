import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { httpsPage } from "./server";

/* A small login provider, "Stroopwafel ID". What it says wrong is tested in Rust: crates/moot-server/tests/it/provider.rs. */

const SECRET = "not-a-real-secret";
const base64 = (data: string | Buffer) => Buffer.from(data).toString("base64url");
type Asked = Record<"state" | "nonce" | "redirect_uri" | "code_challenge", string> & Record<string, string>;

/**
 * Its page is at another name than moot, `moot.test`, as a real one's is: coming back from there, a browser sends only the cookies that
 * go along to another site. It asks who one is each time, with one button for each of `people`, and one for who would rather not.
 */
export async function loginProvider(people: string[]) {
  const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const given = new Map<string, { asked: Asked; sub: string }>();
  /** Everything that has to stay out of moot's log. */
  const secrets = [SECRET];
  /** What each visit asked for. */
  const visits: Asked[] = [];
  let now = () => Date.now(), url = "";

  const token = ({ asked, sub }: { asked: Asked; sub: string }) => {
    const at = Math.floor(now() / 1000);
    const claims = { iss: url, sub, aud: "moot", iat: at, exp: at + 300, auth_time: at, nonce: asked.nonce, email: `${sub}@example.com` };
    const body = `${base64(JSON.stringify({ alg: "RS256", kid: "1" }))}.${base64(JSON.stringify(claims))}`;
    return `${body}.${base64(sign("sha256", Buffer.from(body), privateKey))}`;
  };
  const answers: Record<string, (asked: Asked, req: IncomingMessage, res: ServerResponse) => unknown> = {
    "/.well-known/openid-configuration": () => ({
      issuer: url, authorization_endpoint: page?.url ?? `${url.replace("localhost", "moot.test")}/authorize`, token_endpoint: `${url}/token`, jwks_uri: `${url}/keys`,
      response_types_supported: ["code"], subject_types_supported: ["public"], id_token_signing_alg_values_supported: ["RS256"],
    }),
    "/keys": () => ({ keys: [{ ...publicKey.export({ format: "jwk" }), kid: "1", use: "sig", alg: "RS256" }] }),
    "/authorize": (asked, _, res) => {
      visits.push(asked);
      const back = (answer: Record<string, string>) => `${asked.redirect_uri}?${new URLSearchParams({ ...answer, state: asked.state })}`;
      const links = people.map((sub) => {
        const code = randomBytes(16).toString("hex");
        given.set(code, { asked, sub });
        secrets.push(code, asked.state, `${sub}@example.com`);
        return [back({ code }), `I am ${sub}`];
      });
      links.push([back({ error: "access_denied" }), "No"]);
      res.setHeader("content-type", "text/html");
      res.end(`<!doctype html><html lang="en"><title>Stroopwafel ID</title><link rel="icon" href="data:,"><h1>Stroopwafel ID</h1>${links.map(([to, text]) => `<p><a href="${to!.replaceAll("&", "&amp;")}">${text}</a></p>`).join("")}`);
    },
    "/token": ({ code, code_verifier, redirect_uri }, { headers }, res) => {
      const one = given.get(code!), client = `Basic ${Buffer.from(`moot:${SECRET}`).toString("base64")}`;
      given.delete(code!);
      const fits = one && headers.authorization === client && one.asked.redirect_uri === redirect_uri && one.asked.code_challenge === base64(createHash("sha256").update(code_verifier!).digest());
      if (fits) return { access_token: "nothing", token_type: "Bearer", id_token: token(one) };
      res.statusCode = 400;
      return { error: "invalid_grant" };
    },
  };

  const server = createServer(async (req, res) => {
    let body = "";
    for await (const part of req) body += part;
    const { pathname, searchParams } = new URL(req.url!, "http://x"), answer = answers[pathname];
    const said = answer?.(Object.fromEntries([...searchParams, ...new URLSearchParams(body)]) as Asked, req, res);
    if (!answer) res.statusCode = 404;
    if (!res.writableEnded) res.setHeader("content-type", "application/json").end(JSON.stringify(said ?? {}));
  });
  await new Promise<void>((ready) => { server.listen(0, "127.0.0.1", ready); });
  const port = (server.address() as AddressInfo).port;
  const page = await httpsPage(port, "/authorize", "127.0.0.1");
  const loopback = `http://localhost:${port}`;
  url = process.env.MOOT_E2E_WORKER ? "https://id.example" : loopback;
  return {
    /** What moot is told of it. */
    env: { MOOT_OIDC_ISSUER: loopback, MOOT_OIDC_CLIENT_ID: "moot", MOOT_OIDC_CLIENT_SECRET: SECRET, MOOT_OIDC_NAME: "Stroopwafel ID" },
    secrets,
    visits,
    /** Its clock stands still, at the time that moot has. */
    at: (time: number) => { now = () => time; },
    [Symbol.asyncDispose]: async () => { await page?.close(); server.closeAllConnections(); await new Promise((done) => server.close(done)); },
  };
}
