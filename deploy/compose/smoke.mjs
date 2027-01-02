// The Docker job has already built moot:ci. Use only a disposable Compose project and Caddy's local CA.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Passkey } from "../../crates/moot-web/ui/e2e/passkey.ts";

assert.equal(process.env.GITHUB_ACTIONS, "true", "Run only in the Docker job");
assert.equal(process.platform, "linux");
const source = readFileSync(new URL("docker-compose.yml", import.meta.url), "utf8");
const guide = readFileSync(new URL("README.md", import.meta.url), "utf8");
const examples = Array.from(guide.matchAll(/^```toml\n([^`]+)^```$/gm), match => match[1]);
assert.equal(examples.length, 5, "Check every TOML example in the guide");
const [local, postgres, s3, azure, sas] = examples;
const fixtures = {
  "oidc-secret": "not-a-real-secret",
  "postgres-url": "postgresql:///postgres?user=postgres&host=/socket&sslmode=disable",
  "aws-id": "not-a-real-id",
  "aws-key": "not-a-real-key",
  "azure-key": Buffer.from("not-a-real-key").toString("base64"),
  "azure-sas-token": "sv=2023-11-03&sr=c&sp=rcwdl&se=2035-01-01T00%3A00%3A00Z&sig=not-a-real-signature%3D",
};
const project = `moot-smoke-${randomUUID()}`;
const cwd = mkdtempSync(join(process.env.RUNNER_TEMP, "moot-compose-"));
const run = (command, args, input) => execFileSync(command, args, {
  cwd, input, encoding: "utf8", stdio: ["pipe", "pipe", "inherit"],
  env: { ...process.env, MOOT_HOST: undefined, MOOT_VERSION: undefined },
});
const compose = (...args) => run("docker", ["compose", "-p", project, "-f", "docker-compose.yml", "-f", "ci.yml", ...args]);
const write = (name, data) => writeFileSync(join(cwd, name), data, { mode: 0o600 });
const ci = `services:
  caddy:
    ports: !override ["127.0.0.1::443"]
  moot:
    image: moot:ci
    pull_policy: never
`;

// Enable the shipped mounts, never settings or secrets from the checkout.
function configure(toml, secrets, init = []) {
  let file = source.replace("# - ./config.toml", "- ./config.toml")
    .replace("# secrets: [oidc-secret]", `secrets: [${secrets.join(", ")}]`)
    .replace(/^# secrets:$/m, "secrets:");
  for (const name of secrets) file = file.replace(`#   ${name}:`, `  ${name}:`);
  for (const name of init) file = file.replace(`# ${name}:`, `${name}:`);
  write("docker-compose.yml", file);
  rmSync(join(cwd, "config.toml"), { force: true });
  write("config.toml", toml);
  run("chmod", ["400", "config.toml"]);
  run("sudo", ["-n", "chown", "10001", "config.toml"]);
  const settings = check();
  for (const line of toml.trim().split("\n")) assert.ok(settings.includes(`\n${line} `), `Missing ${line}`);
  for (const name of ["MOOT_POSTGRES_INIT", "MOOT_UPLOAD_INIT"]) {
    assert.equal(settings.includes(`# ${name}, not shown`), init.includes(name));
  }
  return settings;
}

function check() {
  const settings = compose("run", "--rm", "--no-deps", "-T", "moot", "config");
  for (const value of Object.values(fixtures)) assert.ok(!settings.includes(value), "config showed a secret");
  assert.match(settings, /^addr = "0\.0\.0\.0:8484" +# MOOT_ADDR$/m);
  assert.match(settings, /^data = "\/data" +# MOOT_DATA$/m);
  assert.match(settings, /^url = "https:\/\/localhost" +# MOOT_URL$/m);
  return settings;
}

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
const call = (op, input) => JSON.parse(request(`/stroopwafel/api/v1/${op}`, input));
const info = () => JSON.parse(request("/api/v1/server.info", {}));
const exec = (...args) => compose("exec", "-T", "moot", "moot", ...args);

function start(settings) {
  const { moot, caddy } = JSON.parse(compose("config", "--format", "json")).services;
  assert.equal(moot.image, "moot:ci");
  assert.equal(moot.ports?.length ?? 0, 0);
  assert.deepEqual(caddy.ports.map(({ host_ip, target }) => [host_ip, target]), [["127.0.0.1", 443]]);
  compose("up", "--wait", "--wait-timeout", "60", "--force-recreate");
  assert.equal(exec("config"), settings);
  const address = compose("port", "caddy", "443").trim();
  assert.match(address, /^127\.0\.0\.1:\d+$/);
  port = address.split(":")[1];
}

function trustLocalCA() {
  write("root.crt", compose("exec", "-T", "caddy", "sh", "-ec", `
    root=/data/caddy/pki/authorities/local/root.crt
    for i in $(seq 1 30); do if test -s "$root"; then cat "$root"; exit; fi; sleep 1; done
    exit 1`));
}

function setup() {
  assert.equal(request("/healthz"), "ok");
  assert.equal(info().needs_setup, true);
  const link = exec("setup-link").trim();
  assert.ok(link.startsWith(`${origin}/setup#`) && new URL(link).hash.length > 1, "Expected a local setup link");
  const startSetup = JSON.parse(request("/api/v1/setup.start", {
    token: new URL(link).hash.slice(1), workspace_name: "Stroopwafel", workspace_address: "stroopwafel", name: "Sanne", handle: "sanne",
  }));
  request("/api/v1/setup.finish", Passkey.make(startSetup, origin).input);
}

function signIn() {
  const link = exec("sign-in-link", "sanne").trim();
  assert.ok(link.startsWith(`${origin}/link#`), "Expected a local sign-in link");
  rmSync(join(cwd, "cookies"));
  request("/api/v1/auth.use_link", { token: new URL(link).hash.slice(1) });
}

try {
  // Only substitutions reach Compose. Forwarding .env would make this invalid database stop moot.
  write(".env", "MOOT_HOST=localhost\nMOOT_DATABASE=invalid\n");
  write("docker-compose.yml", source);
  write("ci.yml", ci);
  start(check());
  trustLocalCA();
  setup();
  const bytes = "The front wheel needs a new tyre.\n";
  const { file } = call("file.upload", { name: "notes.txt", content: Buffer.from(bytes).toString("base64") });
  const text = "Notes of the meeting";
  const sent = call("message.send", { channel: "general", text, file_ids: [file.id] });
  compose("down");

  for (const [name, value] of Object.entries(fixtures)) write(name, value + "\n");
  run("chmod", ["400", ...Object.keys(fixtures)]);
  run("sudo", ["-n", "chown", "10001", ...Object.keys(fixtures)]);
  start(configure(local + `oidc_issuer = "https://id.example.com"
oidc_client_id = "moot"
oidc_client_secret_file = "/run/secrets/oidc-secret"
oidc_name = "Stroopwafel ID"
`, ["oidc-secret"]));
  assert.equal(request("/healthz"), "ok");
  assert.equal(info().provider, "Stroopwafel ID");
  const message = call("message.show", { message_id: sent.id });
  assert.equal(message.text, text);
  assert.equal(message.files[0].id, file.id);
  assert.equal(request(message.files[0].url), bytes);
  signIn();
  console.log("Compose kept the certificate authority, message and attachment and read the private settings.");
  compose("down", "--volumes");
  rmSync(join(cwd, "cookies"));

  // No network or running service for provider examples. The binary must read the mounted secrets offline.
  write("ci.yml", ci + "    network_mode: none\n");
  configure(postgres + s3, ["postgres-url", "aws-id", "aws-key"], ["MOOT_POSTGRES_INIT", "MOOT_UPLOAD_INIT"]);
  configure(azure, ["azure-key"], ["MOOT_UPLOAD_INIT"]);
  configure(sas, ["azure-sas-token"], ["MOOT_UPLOAD_INIT"]);
  compose("down", "--volumes");

  // A fresh database on a private 0700 socket. Only the socket is shared with moot, never the database files.
  write("ci.yml", ci + `    volumes: ["pg-socket:/socket:ro"]
    depends_on:
      db: {condition: service_healthy}
  db:
    image: postgres:17-trixie
    network_mode: none
    environment:
      POSTGRES_PASSWORD: not-a-real-password
    volumes: ["pg-socket:/var/run/postgresql", "pg-data:/var/lib/postgresql/data"]
    command:
      - sh
      - -ec
      - |
        chown 10001 /var/lib/postgresql/data /var/run/postgresql
        exec gosu 10001:10001 docker-entrypoint.sh postgres -c listen_addresses=
    healthcheck:
      # The entrypoint sets 03775 for initialization. Make the socket private before letting moot start.
      test: [CMD-SHELL, "grep -qx postgres /proc/1/comm && chmod 700 /var/run/postgresql && pg_isready -U postgres"]
      interval: 1s
      retries: 30
volumes:
  pg-socket:
  pg-data:
`);
  start(configure(postgres, ["postgres-url"], ["MOOT_POSTGRES_INIT"]));
  trustLocalCA();
  assert.equal(request("/healthz"), "ok");
  compose("down");
  start(configure(postgres, ["postgres-url"]));
  compose("exec", "-T", "moot", "sh", "-ec", "test -s /data/postgres.instance && test ! -e /data/server.db");
  setup();
  signIn();
  console.log("Compose checked the provider examples offline and used Postgres for both links after restart.");
} finally {
  try {
    compose("down", "--volumes");
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}
