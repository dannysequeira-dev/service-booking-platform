import { expect, type Page } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { login, newApi, type Playwright } from "./api.ts";
import { env, SLUG } from "./env.ts";
import { mailLink } from "./mailpit.ts";
import { booking } from "./stack.ts";
import { acceptInvite } from "./ui.ts";

// A business has one owner, so the synthetic account is remembered per stack between runs.
const file = join(dirname(fileURLToPath(import.meta.url)), "..", ".auth", `${env.composeProject}.json`);

const state = file.replace(/\.json$/, ".state.json");

export interface Credentials {
  email: string;
  password: string;
}

/** For a long-lived stack that already has an owner: that synthetic account, from the environment. */
function known(): Credentials | null {
  const { E2E_OWNER_EMAIL: email, E2E_OWNER_PASSWORD: password } = process.env;
  if (email && password) return { email, password };
  try {
    return JSON.parse(readFileSync(file, "utf8")) as Credentials;
  } catch {
    return null;
  }
}

async function cached(playwright: Playwright): Promise<Credentials | null> {
  const saved = known();
  if (!saved) return null;
  const api = await newApi(playwright);
  const status = (await login(api, saved.email, saved.password)).status();
  await api.dispose();
  // 401 means this stack does not know the account (recreated); anything else is a real error.
  if (status === 401) return null;
  expect(status, "cached owner login").toBeLessThan(300);
  return saved;
}

/** Cached owner, or: operator bootstrap, Mailpit invitation, acceptance in `page`. */
export async function ensureOwner(playwright: Playwright, page: Page): Promise<Credentials> {
  const existing = await cached(playwright);
  if (existing) return existing;
  const stamp = `${Date.now().toString(36)}-${Math.floor(Math.random() * 1e6)}`;
  const owner = { email: `e2e-owner-${stamp}@example.test`, password: `synthetic owner passphrase ${stamp}` };
  const result = booking("bootstrap-owner", "--email", owner.email, "--business-slug", SLUG);
  expect(result.status, `bootstrap-owner failed (if this stack already has an owner, set E2E_OWNER_EMAIL and E2E_OWNER_PASSWORD, or use "test:isolated"): ${result.output}`).toBe(0);
  await acceptInvite(page, await mailLink(owner.email, "accept-invite"), "Propietaria", owner.password);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, JSON.stringify(owner));
  return owner;
}

/**
 * Path of the owner's saved session, signing in only when it is missing or dead: the API limits
 * logins per account, so the whole run shares one session.
 */
export async function ownerState(playwright: Playwright, page: Page): Promise<string> {
  try {
    const api = await playwright.request.newContext({ baseURL: env.baseUrl, storageState: state });
    const alive = (await api.get("/api/v1/auth/me")).ok();
    await api.dispose();
    if (alive) return state;
  } catch {
    // no saved session yet
  }
  const owner = await ensureOwner(playwright, page);
  const api = await newApi(playwright);
  expect((await login(api, owner.email, owner.password)).status(), "owner login").toBeLessThan(300);
  mkdirSync(dirname(state), { recursive: true });
  await api.storageState({ path: state });
  await api.dispose();
  return state;
}
