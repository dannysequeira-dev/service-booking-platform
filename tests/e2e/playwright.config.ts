import { defineConfig, devices } from "@playwright/test";
import { createHash, X509Certificate } from "node:crypto";
import { readFileSync } from "node:fs";
import { artifacts, env } from "./lib/env.ts";

// Chromium cannot be handed a CA file. Pin trust to the public key of exactly the certificate in
// E2E_CA_FILE; every other certificate error still fails. Hostname and chain are verified strictly
// by Node in global-setup and for every API request (NODE_EXTRA_CA_CERTS).
const spki = createHash("sha256")
  .update(new X509Certificate(readFileSync(env.caFile)).publicKey.export({ type: "spki", format: "der" }))
  .digest("base64");

const shared = {
  baseURL: env.baseUrl,
  locale: "es-CR",
  timezoneId: "America/Costa_Rica",
  // The product is light only: the whole suite runs under a dark OS preference.
  colorScheme: "dark" as const,
  launchOptions: { args: [`--ignore-certificate-errors-spki-list=${spki}`] },
  screenshot: "only-on-failure" as const,
};

export default defineConfig({
  testDir: "./specs",
  outputDir: `${artifacts}/results`,
  globalSetup: "./global-setup.ts",
  // One shared stack and business settings: serial, no retries (a flake is a finding).
  workers: 1,
  retries: 0,
  forbidOnly: !!process.env.CI,
  timeout: 120_000,
  expect: { timeout: 15_000 },
  reporter: [["list"]],
  projects: [
    { name: "mobile", use: { ...devices["Pixel 7"], ...shared, viewport: { width: 360, height: 800 } } },
    { name: "desktop", use: { ...devices["Desktop Chrome"], ...shared, viewport: { width: 1280, height: 900 } } },
  ],
});
