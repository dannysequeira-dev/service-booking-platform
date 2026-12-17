import { env } from "../lib/env.ts";
import { expect, inspect, test } from "../lib/test.ts";

const PAGES = ["/", "/reservar", "/ingresar", "/registro", "/forgot-password", "/terminos", "/privacidad", "/cookies", "/contacto"];

test("public pages: light under a dark preference, accessible, no overflow, only necessary cookies", async ({ actor }) => {
  test.setTimeout(240_000);
  const { page, context } = await actor();
  for (const path of PAGES) {
    const response = await page.goto(path);
    expect(response!.status(), path).toBe(200);
    await expect(page.getByRole("heading", { level: 1 }), path).toHaveCount(1);
    await inspect(page, `public${path === "/" ? "-home" : path.replaceAll("/", "-")}`);
  }
  for (const cookie of await context.cookies()) expect(cookie.name, "anonymous visitors get no session").toBe("__Host-preauth");
  expect(await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches), "the preference really is dark").toBe(true);
});

test("tablet and wide layouts do not overflow", async ({ actor }) => {
  test.skip(test.info().project.name !== "desktop", "explicit widths, once");
  const { page } = await actor();
  for (const width of [768, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    for (const path of ["/", "/reservar", "/registro"]) {
      await page.goto(path);
      await inspect(page, `w${width}${path === "/" ? "-home" : path.replaceAll("/", "-")}`);
    }
  }
});

test("keyboard: skip link first, form errors focused and described", async ({ actor }) => {
  const { page } = await actor();
  await page.goto("/ingresar");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Saltar al contenido" })).toBeFocused();
  await page.getByLabel("Correo electrónico").focus();
  await page.keyboard.press("Enter");
  const summary = page.getByRole("alert").filter({ hasText: "No se pudo enviar el formulario" });
  await expect(summary).toBeFocused();
  await expect(page.getByLabel("Correo electrónico")).toHaveAttribute("aria-invalid", "true");
  await expect(page.getByLabel("Correo electrónico")).toHaveAccessibleDescription("Este campo es obligatorio.");
  await inspect(page, "login-errors");
});

test("login answers are generic and the API cookie is __Host-, Secure and HttpOnly", async ({ request }) => {
  const config = await request.get("/api/v1/auth/config");
  for (const header of config.headersArray().filter((h) => h.name.toLowerCase() === "set-cookie")) {
    expect(header.value).toMatch(/^__Host-/);
    expect(header.value).toMatch(/; Secure(;|$)/);
    expect(header.value).toMatch(/; HttpOnly(;|$)/);
    expect(header.value).not.toMatch(/; Domain=/i);
  }
  const { csrfToken } = (await config.json()) as { csrfToken: string };
  const unknown = await request.post("/api/v1/auth/login", {
    headers: { origin: new URL(env.baseUrl).origin, "x-csrf-token": csrfToken },
    data: { email: "nobody-e2e@example.test", password: "synthetic wrong passphrase" },
  });
  expect(unknown.status()).toBe(401);
});
