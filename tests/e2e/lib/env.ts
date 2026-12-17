import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
export const artifacts = join(root, ".artifacts", "e2e");

const need = (name: string) => {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set; run the suite with "pnpm --filter @booking/e2e test"`);
  return value;
};

export const env = {
  baseUrl: need("E2E_BASE_URL").replace(/\/$/, ""),
  mailpitUrl: need("E2E_MAILPIT_URL").replace(/\/$/, ""),
  caFile: need("E2E_CA_FILE"),
  composeProject: need("E2E_COMPOSE_PROJECT"),
};

/** The single business the web app serves (BUSINESS_SLUG). */
export const SLUG = process.env.E2E_BUSINESS_SLUG || "demo-salon";
