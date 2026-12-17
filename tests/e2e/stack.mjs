// Disposable stack for local development of the suite: own compose project and host ports,
// already built images (RELEASE_TAG, default "dev"), never builds. Removes only what it created.
// Usage: node stack.mjs [--keep] [playwright arguments]
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { chmodSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const project = process.env.E2E_COMPOSE_PROJECT || "service-booking-e2e";
if (project === "service-booking") {
  console.error("e2e: the disposable stack must not reuse the development project");
  process.exit(1);
}
const temp = mkdtempSync(join(process.env.E2E_TLS_PARENT || tmpdir(), "sbp-e2e-"));
const tlsDir = join(temp, "tls");
mkdirSync(tlsDir);
chmodSync(tlsDir, 0o755);
const password = randomBytes(24).toString("hex");
const env = {
  ...process.env,
  RELEASE_TAG: process.env.RELEASE_TAG || "dev",
  APP_ENV: "development",
  TLS_MODE: "local-self-signed",
  PUBLIC_BASE_URL: "https://localhost:28443",
  NGINX_SERVER_NAME: "localhost",
  NGINX_CANONICAL_AUTHORITY: "localhost:28443",
  NGINX_CANONICAL_PORT: "28443",
  HTTP_HOST_PORT: "28080",
  HTTPS_HOST_PORT: "28443",
  MAILPIT_HOST_PORT: "28025",
  INGRESS_BIND: "127.0.0.1",
  TLS_CERT_DIR: tlsDir,
  TLS_TOOL_UID: process.platform === "linux" ? String(process.getuid()) : "101",
  TLS_TOOL_GID: process.platform === "linux" ? String(process.getgid()) : "101",
  POSTGRES_DB: "appointments",
  POSTGRES_USER: "appointments",
  POSTGRES_PASSWORD: password,
  DATABASE_URL: `postgresql://appointments:${password}@db:5432/appointments`,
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
const compose = (...args) =>
  spawnSync("docker", ["compose", "--env-file", ".env.example", "-p", project, "-f", "compose.yaml", "-f", "compose.dev.yaml", ...args], {
    cwd: root, env, stdio: "inherit",
  }).status ?? 1;

const keep = process.argv.includes("--keep");
let status = 1;
try {
  status = compose("--profile", "tls", "run", "--rm", "--no-deps", "tls-tool")
    || compose("up", "-d", "--no-build", "--wait", "--wait-timeout", "240");
  if (status === 0) {
    status = spawnSync(process.execPath, [join(here, "run.mjs"), ...process.argv.slice(2).filter((a) => a !== "--keep")], {
      stdio: "inherit",
      env: {
        ...env,
        E2E_BASE_URL: env.PUBLIC_BASE_URL,
        E2E_MAILPIT_URL: "http://127.0.0.1:28025",
        E2E_CA_FILE: join(tlsDir, "fullchain.pem"),
        E2E_COMPOSE_PROJECT: project,
      },
    }).status ?? 1;
  }
} finally {
  if (keep) console.log(`e2e: stack "${project}" kept; CA ${join(tlsDir, "fullchain.pem")}`);
  else {
    compose("down", "-v", "--remove-orphans");
    rmSync(temp, { recursive: true, force: true });
  }
}
process.exit(status);
