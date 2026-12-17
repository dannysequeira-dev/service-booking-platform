// `pnpm test`: trusts the stack's CA for Node (must be set before the process starts) and runs
// Playwright. TLS verification stays on everywhere.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const caFile = resolve(root, process.env.E2E_CA_FILE || "secrets/tls/local/fullchain.pem");
if (!existsSync(caFile)) {
  console.error(`e2e: CA file not found (${caFile}); set E2E_CA_FILE to the stack's public certificate`);
  process.exit(1);
}
if (process.env.NODE_TLS_REJECT_UNAUTHORIZED === "0") {
  console.error("e2e: refusing to run with TLS verification disabled");
  process.exit(1);
}
const env = {
  ...process.env,
  E2E_BASE_URL: process.env.E2E_BASE_URL || "https://localhost:8443",
  E2E_MAILPIT_URL: process.env.E2E_MAILPIT_URL || "http://127.0.0.1:8025",
  E2E_COMPOSE_PROJECT: process.env.E2E_COMPOSE_PROJECT || "service-booking",
  E2E_CA_FILE: caFile,
  NODE_EXTRA_CA_CERTS: caFile,
};
const cli = resolve(here, "node_modules/@playwright/test/cli.js");
const result = spawnSync(process.execPath, [cli, "test", ...process.argv.slice(2)], { cwd: here, env, stdio: "inherit" });
process.exit(result.status ?? 1);
