// The Docker job has already built moot:ci. Use only a disposable Compose project and Caddy's local CA.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Passkey } from "../../crates/moot-web/ui/e2e/passkey.ts";

assert.equal(process.env.GITHUB_ACTIONS, "true", "Run only in the Docker job");
const source = readFileSync(new URL("docker-compose.yml", import.meta.url), "utf8");
const project = `moot-smoke-${randomUUID()}`;
const cwd = mkdtempSync(join(process.env.RUNNER_TEMP, "moot-compose-"));
const run = (command, args, input) => execFileSync(command, args, {
  cwd, input, encoding: "utf8", stdio: ["pipe", "pipe", "inherit"],
  env: { ...process.env, MOOT_HOST: "localhost" },
});
const compose = (...args) => run("docker", ["compose", "-p", project, "-f", "docker-compose.yml", "-f", "ci.yml", ...args]);
const write = (name, data) => writeFileSync(join(cwd, name), data, { mode: 0o600 });

// Keep Host, Origin and the passkey's address the same even when Docker assigns a new port.
const origin = "https://localhost";
let port;
function request(path, input) {
  // The local certificate may not be ready yet. Never retry a write.
  const wait = path === "/healthz" ? ["--retry", "20", "--retry-delay", "1", "--retry-all-errors"] : [];
  return run("curl", ["-q", "-fsS", "--noproxy", "*", "--max-time", "10", "--cacert", "root.crt", ...wait,
    "--connect-to", `localhost:443:127.0.0.1:${port}`, "--cookie", "cookies", "--cookie-jar", "cookies",
    "-H", `Origin: ${origin}`, ...(input ? ["--json", "@-"] : []), origin + path], JSON.stringify(input));
}
const call = (op, input) => JSON.parse(request(`/bikes/api/v1/${op}`, input));
const info = () => JSON.parse(request("/api/v1/server.info", {}));

function start() {
  const { moot, caddy } = JSON.parse(compose("config", "--format", "json")).services;
  assert.equal(moot.image, "moot:ci");
  assert.equal(moot.ports?.length ?? 0, 0);
  assert.deepEqual(caddy.ports.map(({ host_ip, target }) => [host_ip, target]), [["127.0.0.1", 443]]);
  compose("up", "--wait", "--wait-timeout", "60");
  const address = compose("port", "caddy", "443").trim();
  assert.match(address, /^127\.0\.0\.1:\d+$/);
  port = address.split(":")[1];
}

try {
  write("docker-compose.yml", source);
  write("ci.yml", `services:
  moot:
    image: moot:ci
    pull_policy: never
  caddy:
    ports: !override ["127.0.0.1::443"]
`);
  start();
  // Trust only this project's CA, including after both containers have been removed.
  write("root.crt", compose("exec", "-T", "caddy", "sh", "-ec", `
    root=/data/caddy/pki/authorities/local/root.crt
    for i in $(seq 1 30); do if test -s "$root"; then cat "$root"; exit; fi; sleep 1; done
    exit 1`));
  assert.equal(request("/healthz"), "ok");
  assert.equal(info().needs_setup, true);
  const link = compose("exec", "-T", "moot", "moot", "setup-link").trim();
  assert.ok(link.startsWith(`${origin}/setup#`) && new URL(link).hash.length > 1, "Expected a local setup link");
  const startSetup = JSON.parse(request("/api/v1/setup.start", {
    token: new URL(link).hash.slice(1), workspace_name: "Bikes", workspace_address: "bikes", name: "Mia", handle: "mia",
  }));
  request("/api/v1/setup.finish", Passkey.make(startSetup, origin).input);
  const bytes = "The front wheel needs a new tyre.\n";
  const { file } = call("file.upload", { name: "notes.txt", content: Buffer.from(bytes).toString("base64") });
  const text = "Workshop notes";
  const sent = call("message.send", { channel: "general", text, file_ids: [file.id] });
  compose("down");

  // Enable the actual examples in a private copy, never settings or secrets from the checkout.
  write("config.toml", `oidc_issuer = "https://id.example.com"
oidc_client_id = "moot"
oidc_client_secret_file = "/run/secrets/oidc-secret"
oidc_name = "Workshop ID"
`);
  write("oidc-secret", "not-a-real-secret\n");
  run("chmod", ["400", "config.toml", "oidc-secret"]);
  run("sudo", ["-n", "chown", "10001", "config.toml", "oidc-secret"]);
  write("docker-compose.yml", source.replace("# - ./config.toml", "- ./config.toml")
    .replace("# secrets: [oidc-secret]", "secrets: [oidc-secret]")
    .replace(/^# (secrets:|  oidc-secret:|    file: .*)$/gm, "$1"));
  start();
  assert.equal(request("/healthz"), "ok");
  assert.equal(info().provider, "Workshop ID");
  const message = call("message.show", { message_id: sent.id });
  assert.equal(message.text, text);
  assert.equal(message.files[0].id, file.id);
  assert.equal(request(message.files[0].url), bytes);
  console.log("Compose kept the certificate authority, message and attachment and read the private settings.");
} finally {
  try {
    compose("down", "--volumes");
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}
