import AxeBuilder from "@axe-core/playwright";
import { test as base, expect, type APIRequestContext, type BrowserContext, type Page } from "@playwright/test";
import { createCatalog, createCustomer, type Catalog, type Customer } from "./data.ts";
import { artifacts, env } from "./env.ts";
import { ownerState } from "./owner.ts";

export { expect };

const COOKIES = ["__Host-session", "__Host-preauth"];

type StorageState = string | Awaited<ReturnType<APIRequestContext["storageState"]>>;

export interface Actor {
  context: BrowserContext;
  page: Page;
  /** Declares an HTTP error this test provokes on purpose. */
  allow: (status: number, path: RegExp) => void;
}

/** Fails the test on console errors, page errors, failed or unexpected HTTP, or off-origin traffic. */
function monitor(context: BrowserContext) {
  const problems: string[] = [];
  // The shell asks who is signed in on every load; anonymous visitors get 401 by design.
  const allowed: [number, RegExp][] = [[401, /^\/api\/v1\/auth\/me$/]];
  const origin = new URL(env.baseUrl).origin;
  context.on("request", (request) => {
    const url = new URL(request.url());
    if (/^(https?|wss?):$/.test(url.protocol) && url.origin !== origin) problems.push(`off-origin request: ${url.origin}`);
  });
  context.on("response", (response) => {
    if (response.status() < 400) return;
    const path = new URL(response.url()).pathname;
    if (!allowed.some(([status, pattern]) => status === response.status() && pattern.test(path))) {
      problems.push(`HTTP ${response.status()} ${response.request().method()} ${path}`);
    }
  });
  context.on("requestfailed", (request) => {
    const reason = request.failure()?.errorText ?? "";
    // Navigations and reloads cancel in-flight requests.
    if (!reason.includes("ERR_ABORTED")) problems.push(`request failed: ${new URL(request.url()).pathname} ${reason}`);
  });
  context.on("page", (page) => {
    page.on("pageerror", (error) => problems.push(`page error: ${error.message}`));
    page.on("console", (message) => {
      // Resource errors duplicate the response check above, which knows what was expected.
      if (message.type() === "error" && !message.text().startsWith("Failed to load resource")) {
        problems.push(`console: ${message.text()}`);
      }
    });
  });
  return { problems, allow: (status: number, path: RegExp) => void allowed.push([status, path]) };
}

/** Only necessary cookies, all __Host- prefixed, Secure and HttpOnly; nothing in localStorage. */
export async function expectNecessaryCookiesOnly(context: BrowserContext) {
  for (const cookie of await context.cookies()) {
    expect(COOKIES, "unexpected cookie").toContain(cookie.name);
    expect(
      { secure: cookie.secure, httpOnly: cookie.httpOnly, path: cookie.path, sameSite: cookie.sameSite, host: cookie.domain },
      `${cookie.name} attributes`,
    ).toEqual({ secure: true, httpOnly: true, path: "/", sameSite: "Lax", host: new URL(env.baseUrl).hostname });
  }
  for (const page of context.pages()) {
    if (!page.url().startsWith(env.baseUrl)) continue;
    expect(await page.evaluate(() => Object.keys(window.localStorage)), "localStorage keys").toEqual([]);
  }
}

/** Screenshot plus the light-theme, horizontal overflow and WCAG A/AA checks of the current view. */
export async function inspect(page: Page, name: string) {
  await page.waitForLoadState("networkidle");
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await page.screenshot({ path: `${artifacts}/screens/${base.info().project.name}/${name}.png`, fullPage: true });
  const view = await page.evaluate(() => ({
    scheme: getComputedStyle(document.documentElement).colorScheme,
    canvas: getComputedStyle(document.body).backgroundColor,
    overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    lang: document.documentElement.lang,
  }));
  expect.soft(view, `${name}: theme, overflow and language`).toEqual({ scheme: "light", canvas: "rgb(248, 250, 253)", overflow: 0, lang: "es-CR" });
  const axe = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"]).analyze();
  expect.soft(
    axe.violations.map((v) => `${v.id} (${v.impact}): ${v.nodes.slice(0, 4).map((n) => n.target.join(" ")).join(" | ")}`),
    `${name}: accessibility violations`,
  ).toEqual([]);
}

export const test = base.extend<
  { actor: (options?: { storageState?: StorageState }) => Promise<Actor> },
  { ownerApi: APIRequestContext; catalog: Catalog; customer: Customer }
>({
  actor: async ({ browser, contextOptions, viewport, userAgent, deviceScaleFactor, isMobile, hasTouch, locale, timezoneId, colorScheme }, use) => {
    const made: { context: BrowserContext; problems: string[] }[] = [];
    await use(async (options = {}) => {
      const context = await browser.newContext({
        ...contextOptions, baseURL: env.baseUrl, viewport, userAgent, deviceScaleFactor, isMobile, hasTouch, locale, timezoneId, colorScheme, ...options,
      });
      const watch = monitor(context);
      made.push({ context, problems: watch.problems });
      return { context, page: await context.newPage(), allow: watch.allow };
    });
    for (const { context, problems } of made) {
      await expectNecessaryCookiesOnly(context);
      await context.close();
      expect.soft(problems, "browser console/network problems").toEqual([]);
    }
  },
  ownerApi: [async ({ playwright, browser }, use) => {
    const context = await browser.newContext({ baseURL: env.baseUrl, locale: "es-CR" });
    const storageState = await ownerState(playwright, await context.newPage());
    await context.close();
    const api = await playwright.request.newContext({ baseURL: env.baseUrl, storageState });
    await use(api);
    await api.dispose();
  }, { scope: "worker", timeout: 120_000 }],
  catalog: [async ({ ownerApi }, use, info) => {
    await use(await createCatalog(ownerApi, info.project.name));
  }, { scope: "worker" }],
  customer: [async ({ playwright }, use, info) => {
    const customer = await createCustomer(playwright, info.project.name);
    await use(customer);
    await customer.api.dispose();
  }, { scope: "worker", timeout: 120_000 }],
});
