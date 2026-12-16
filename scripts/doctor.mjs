#!/usr/bin/env node
// Checks Docker and prepares local configuration. Never overwrites .env and never prints secrets.
//   node scripts/doctor.mjs          check, create .env and the certificate directory
//   node scripts/doctor.mjs --tls    also run the tls-tool (keeps an existing valid pair)
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

function docker(args) {
  const result = spawnSync("docker", args, { cwd: root, encoding: "utf8" });
  return result.status === 0 ? result.stdout.trim() : null;
}

function fail(message) {
  console.error(`doctor: ${message}`);
  process.exit(1);
}

if (docker(["--version"]) === null) fail("Docker CLI not found (install Docker Desktop or Docker Engine).");
const osType = docker(["info", "--format", "{{.OSType}}"]);
if (osType === null) fail("Docker daemon is not reachable; start Docker.");
if (osType !== "linux") fail("Docker must run Linux containers.");
const compose = docker(["compose", "version", "--short"]);
if (compose === null) fail("Docker Compose v2 is required.");
const [major, minor] = compose.replace(/^v/, "").split(".").map(Number);
if (major < 2 || (major === 2 && minor < 24)) fail(`Docker Compose 2.24 or newer is required (found ${compose}).`);
console.log(`ok   Docker daemon (linux containers), Compose ${compose}`);

const envPath = join(root, ".env");
if (existsSync(envPath)) {
  console.log("ok   .env exists; left unchanged");
} else {
  const password = randomBytes(24).toString("hex"); // hex is safe inside DATABASE_URL
  let text = readFileSync(join(root, ".env.example"), "utf8")
    .replaceAll("CHANGE_ME_LOCAL", password)
    .replace(/^SESSION_SIGNING_SECRET=.*$/m, () => `SESSION_SIGNING_SECRET=${randomBytes(48).toString("base64")}`)
    .replace(/^JOB_PAYLOAD_ENCRYPTION_KEY=.*$/m, () => `JOB_PAYLOAD_ENCRYPTION_KEY=${randomBytes(32).toString("base64")}`);
  if (process.platform === "linux") {
    text = text
      .replace(/^TLS_TOOL_UID=.*$/m, `TLS_TOOL_UID=${process.getuid()}`)
      .replace(/^TLS_TOOL_GID=.*$/m, `TLS_TOOL_GID=${process.getgid()}`);
  }
  if (text.includes("CHANGE_ME")) fail(".env.example has a placeholder this script does not know how to fill.");
  writeFileSync(envPath, text, { flag: "wx", mode: 0o600 });
  console.log("ok   .env created with new random local secrets (not shown)");
}

// The 0700 parents protect the dev key on shared hosts; the leaf must be readable by the nginx uid.
for (const [path, mode] of [["secrets", 0o700], ["secrets/tls", 0o700], ["secrets/tls/local", 0o755]]) {
  const full = join(root, path);
  if (!existsSync(full)) {
    mkdirSync(full, { recursive: true });
    chmodSync(full, mode);
  }
}
console.log("ok   certificate directory secrets/tls/local");

const files = ["compose", "-f", "compose.yaml", "-f", "compose.dev.yaml"];
if (process.argv.includes("--tls")) {
  const run = spawnSync("docker", [...files, "--profile", "tls", "run", "--rm", "--build", "tls-tool"], {
    cwd: root,
    stdio: "inherit",
  });
  if (run.status !== 0) fail("tls-tool failed.");
}
if (docker([...files, "config", "--quiet"]) === null) fail("docker compose config failed; check .env values.");
console.log("ok   compose configuration");
if (!existsSync(join(root, "secrets/tls/local/fullchain.pem"))) {
  console.log("next node scripts/doctor.mjs --tls");
}
console.log("next docker compose -f compose.yaml -f compose.dev.yaml up -d --build --wait");
