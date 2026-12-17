#!/usr/bin/env node
// Local quality gate (docs/07-delivery.md). Stops at the first failure and reports the rest as
// NOT RUN. Uses only the disposable compose project "service-booking-test": its volumes are
// removed before and after. .env is never read; all configuration is generated in memory.
import { spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import https from "node:https";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const artifacts = join(root, ".artifacts");
const tlsDir = join(artifacts, "gate", "tls");
const PROJECT = "service-booking-test";
const GATE_IMAGE = "service-booking-rust-gate:gate";
const password = randomBytes(24).toString("hex");
const databaseUrl = `postgresql://appointments:${password}@db:5432/appointments`;

const env = {
  ...process.env,
  RELEASE_TAG: "gate",
  APP_ENV: "development",
  TLS_MODE: "local-self-signed",
  PUBLIC_BASE_URL: "https://localhost:18443",
  NGINX_SERVER_NAME: "localhost",
  NGINX_CANONICAL_AUTHORITY: "localhost:18443",
  NGINX_CANONICAL_PORT: "18443",
  HTTP_HOST_PORT: "18080",
  HTTPS_HOST_PORT: "18443",
  MAILPIT_HOST_PORT: "18025",
  INGRESS_BIND: "127.0.0.1",
  TLS_CERT_DIR: tlsDir,
  TLS_TOOL_UID: process.platform === "linux" ? String(process.getuid()) : "101",
  TLS_TOOL_GID: process.platform === "linux" ? String(process.getgid()) : "101",
  POSTGRES_DB: "appointments",
  POSTGRES_USER: "appointments",
  POSTGRES_PASSWORD: password,
  DATABASE_URL: databaseUrl,
  SESSION_SIGNING_SECRET: randomBytes(48).toString("base64"),
  JOB_PAYLOAD_ENCRYPTION_KEY: randomBytes(32).toString("base64"),
  EMAIL_DRIVER: "smtp",
  SMTP_HOST: "mailpit",
  SMTP_PORT: "1025",
  SMTP_TLS: "none",
  SMTP_USERNAME: "",
  SMTP_PASSWORD: "",
  GOOGLE_OIDC_ENABLED: "false",
  MICROSOFT_OIDC_ENABLED: "false",
  WHATSAPP_DRIVER: "fake",
};

const baseArgs = ["compose", "--env-file", ".env.example", "-p", PROJECT, "-f", "compose.yaml"];
const devArgs = [...baseArgs, "-f", "compose.dev.yaml"];

function exec(command, args, options = {}) {
  const result = spawnSync(command, args, { cwd: root, env, stdio: "inherit", maxBuffer: 1 << 28, ...options });
  if (result.status !== 0) {
    const error = new Error(`${command} ${args.slice(0, 6).join(" ")} exited ${result.status}`);
    error.exitCode = result.status ?? 1;
    throw error;
  }
  return result;
}
const docker = (args, options) => exec("docker", args, options);
const capture = (args, options) => docker(args, { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", ...options }).stdout;
const compose = (args, options) => docker([...devArgs, ...args], options);
// pnpm is a .cmd shim on Windows, so it goes through the shell; arguments are fixed literals.
const pnpm = (args, extra = {}) => exec(`pnpm ${args}`, [], { shell: true, env: { ...env, ...extra } });

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function requireScripts(manifest, names) {
  assert(existsSync(join(root, manifest)), `${manifest} is missing`);
  const scripts = JSON.parse(readFileSync(join(root, manifest), "utf8")).scripts ?? {};
  const missing = names.filter((name) => !scripts[name]);
  assert(missing.length === 0, `${manifest} lacks script(s): ${missing.join(", ")}`);
}

function hashTree(path, hash = createHash("sha256")) {
  for (const entry of readdirSync(path, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    if (entry.name === "node_modules" || entry.name === "dist" || entry.name.endsWith(".tsbuildinfo")) continue;
    const full = join(path, entry.name);
    if (entry.isDirectory()) hashTree(full, hash);
    else hash.update(entry.name).update(readFileSync(full));
  }
  return hash;
}

// Cargo runs in Docker with only the sources it needs mounted read-only (no .env, no secrets).
function cargo(args, { network, capture: captured = false, variables = [] } = {}) {
  return docker(
    [
      "run", "--rm",
      ...(network ? ["--network", network] : []),
      ...["apps/backend", "contracts", "legal"].flatMap((path) => ["-v", `${join(root, path)}:/work/${path}:ro`]),
      "-v", "sbp_cargo_registry:/usr/local/cargo/registry",
      "-v", "sbp_cargo_target:/target",
      "-e", "CARGO_TARGET_DIR=/target",
      ...variables.flatMap((name) => ["-e", name]),
      "-w", "/work/apps/backend",
      GATE_IMAGE, "cargo", ...args,
    ],
    captured ? { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" } : undefined,
  );
}

const results = [];

// Restarted containers may change address; the gateway must follow within this bound.
async function gatewayRecovers(path, limitMs = 15_000) {
  const ca = readFileSync(join(tlsDir, "fullchain.pem"));
  const started = Date.now();
  for (;;) {
    const status = await new Promise((done) =>
      https
        .get({ host: "localhost", port: 18443, path, ca, agent: false, timeout: 3000 }, (res) => { res.resume(); done(res.statusCode); })
        .on("timeout", function () { this.destroy(); })
        .on("error", (error) => done(error.code)));
    if (status === 200) return console.log(`${path} recovered in ${Date.now() - started} ms`);
    assert(Date.now() - started < limitMs, `${path} still ${status} after ${limitMs} ms`);
    await new Promise((done) => setTimeout(done, 500));
  }
}
let rustTests = null;

const steps = [
  ["docker available", () => docker(["info", "--format", "{{.ServerVersion}}"])],
  ["ingress images and TLS/config tests", () => exec(process.execPath, ["ops/nginx/test.mjs"])],
  ["compose config and exposure (dev, prod)", () => {
    const production = {
      ...env, SMTP_HOST: "smtp.invalid", SMTP_PORT: "587", SMTP_TLS: "starttls",
      SMTP_USERNAME: "gate", SMTP_PASSWORD: "gate-only", EMAIL_FROM: "gate@example.test",
      HTTP_HOST_PORT: "80", HTTPS_HOST_PORT: "443",
    };
    const published = (config) =>
      Object.entries(config.services).filter(([, s]) => s.ports?.length).map(([name]) => name).sort().join(",");
    const dev = JSON.parse(capture([...devArgs, "config", "--format", "json"]));
    const prod = JSON.parse(capture([...baseArgs, "-f", "compose.prod.yaml", "config", "--format", "json"], { env: production }));
    assert(published(dev) === "mailpit,nginx", `dev publishes ${published(dev)}`);
    assert(dev.services.mailpit.ports.every((p) => p.host_ip === "127.0.0.1"), "mailpit must bind loopback");
    assert(published(prod) === "nginx", `prod publishes ${published(prod)}`);
    assert(prod.services.nginx.ports.length === 2, "prod must publish exactly two ports");
    assert(!prod.services.mailpit && !prod.services["tls-tool"], "prod includes development services");
    assert(prod.services.api.environment.APP_ENV === "production", "prod api is not in production mode");
  }],
  ["clean disposable test project", () => compose(["down", "-v", "--remove-orphans"])],
  ["rust gate image", () => docker(["build", "-t", GATE_IMAGE, "ops/rust-gate"])],
  ["cargo fetch --locked", () => cargo(["fetch", "--locked"])],
  ["cargo fmt --check", () => cargo(["fmt", "--check"])],
  ["cargo clippy (warnings denied)", () =>
    cargo(["clippy", "--locked", "--all-targets", "--all-features", "--", "-D", "warnings"])],
  ["cargo build --locked", () => cargo(["build", "--locked"])],
  ["cargo test (unit + real PostgreSQL)", () => {
    compose(["up", "-d", "--wait", "db"]);
    env.TEST_DATABASE_URL = databaseUrl;
    let output = "";
    try {
      output = cargo(["test", "--locked", "--offline"], {
        network: `${PROJECT}_data`, capture: true, variables: ["DATABASE_URL", "TEST_DATABASE_URL"],
      }).stdout;
    } finally {
      compose(["down", "-v"]);
    }
    console.log(output);
    rustTests = [...output.matchAll(/test result: \w+\. (\d+) passed/g)].reduce((sum, m) => sum + Number(m[1]), 0);
    assert(rustTests > 0, "no Rust tests ran");
  }],
  ["cargo audit", () => cargo(["audit"])],
  ["pnpm install --frozen-lockfile", () => pnpm("install --frozen-lockfile")],
  ["OpenAPI contract drift", () => {
    const current = cargo(["run", "--locked", "-q", "--", "openapi"], { capture: true }).stdout;
    const checked = readFileSync(join(root, "contracts/openapi.json"), "utf8");
    assert(JSON.stringify(JSON.parse(current)) === JSON.stringify(JSON.parse(checked)), "contracts/openapi.json is stale");
  }],
  ["generated API client drift", () => {
    requireScripts("packages/api-client/package.json", ["generate"]);
    const client = join(root, "packages/api-client");
    const before = hashTree(client).digest("hex");
    pnpm("--filter @booking/api-client run generate");
    assert(hashTree(client).digest("hex") === before, "packages/api-client changed after regeneration");
  }],
  ["web lint, typecheck, unit tests, build", () => {
    requireScripts("apps/web/package.json", ["lint", "typecheck", "test", "build"]);
    for (const script of ["lint", "typecheck", "test", "build"]) {
      pnpm(`--filter "@booking/web..." --if-present run ${script}`);
    }
  }],
  ["pnpm audit (production, high+)", () => pnpm("audit --prod --audit-level high")],
  ["build release images", () => compose(["--profile", "tls", "build"])],
  ["images run as nonroot", () => {
    for (const role of ["nginx", "web", "api", "worker", "migrate", "tls-tool"]) {
      const user = capture(["image", "inspect", "-f", "{{.Config.User}}", `service-booking-${role}:gate`]).trim();
      assert(!["", "0", "root", "0:0"].includes(user), `${role} image runs as root`);
    }
  }],
  ["test stack up and healthy", () => {
    rmSync(tlsDir, { recursive: true, force: true });
    mkdirSync(tlsDir, { recursive: true });
    chmodSync(tlsDir, 0o755);
    compose(["--profile", "tls", "run", "--rm", "tls-tool"]);
    compose(["up", "-d", "--no-build", "--wait", "--wait-timeout", "240"]);
  }],
  ["gateway smoke", () =>
    exec(process.execPath, ["scripts/smoke.mjs"], { env: { ...env, SMOKE_CA_FILE: join(tlsDir, "fullchain.pem") } })],
  ["Mailpit reachable on loopback", async () => {
    const status = await new Promise((done, reject) =>
      http.get("http://127.0.0.1:18025/api/v1/info", (res) => { res.resume(); done(res.statusCode); }).on("error", reject));
    assert(status === 200, `status ${status}`);
  }],
  ["restart recovers", async () => {
    compose(["restart", "api", "web", "worker"]);
    compose(["up", "-d", "--no-build", "--wait", "--wait-timeout", "180"]);
    await gatewayRecovers("/");
    await gatewayRecovers("/api/v1/health/ready");
    exec(process.execPath, ["scripts/smoke.mjs"], { env: { ...env, SMOKE_CA_FILE: join(tlsDir, "fullchain.pem") } });
  }],
  ["Playwright end-to-end", () => {
    requireScripts("tests/e2e/package.json", ["test"]);
    pnpm('--filter "./tests/e2e" run test', {
      E2E_BASE_URL: env.PUBLIC_BASE_URL,
      E2E_MAILPIT_URL: "http://127.0.0.1:18025",
      E2E_CA_FILE: join(tlsDir, "fullchain.pem"),
      E2E_COMPOSE_PROJECT: PROJECT,
    });
  }],
];

let failed = false;
try {
  for (const [name, run] of steps) {
    if (failed) {
      results.push({ name, status: "NOT RUN", exitCode: null });
      continue;
    }
    console.log(`\n=== ${name}`);
    try {
      await run();
      results.push({ name, status: "PASS", exitCode: 0 });
    } catch (error) {
      failed = true;
      console.error(`quality: ${error.message}`);
      results.push({ name, status: "FAIL", exitCode: error.exitCode ?? 1 });
    }
  }
} finally {
  if (failed) spawnSync("docker", [...devArgs, "logs", "--tail", "50"], { cwd: root, env, stdio: "inherit" });
  spawnSync("docker", [...devArgs, "down", "-v", "--remove-orphans"], { cwd: root, env, stdio: "inherit" });
  rmSync(join(artifacts, "gate"), { recursive: true, force: true });
}

const git = (args) => spawnSync("git", args, { cwd: root, encoding: "utf8" }).stdout?.trim() ?? "";
const report = {
  revision: git(["rev-parse", "HEAD"]),
  uncommittedChanges: git(["status", "--porcelain"]) !== "",
  finishedAt: new Date().toISOString(),
  rustTestsPassed: rustTests,
  steps: results,
};
mkdirSync(artifacts, { recursive: true });
writeFileSync(join(artifacts, "quality.json"), `${JSON.stringify(report, null, 2)}\n`);
console.log(`\nquality gate @ ${report.revision}${report.uncommittedChanges ? " (uncommitted changes)" : ""}`);
for (const r of results) console.log(`${r.status.padEnd(7)} ${r.exitCode ?? "-"}  ${r.name}`);
process.exit(failed ? 1 : 0);
