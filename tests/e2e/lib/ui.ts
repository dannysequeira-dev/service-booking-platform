import { expect, type Page } from "@playwright/test";

export async function acceptInvite(page: Page, link: string, givenNames: string, password: string) {
  await page.goto(link);
  await page.getByLabel("Nombres", { exact: true }).fill(givenNames);
  await page.getByLabel("Apellidos", { exact: true }).fill("Sintética");
  await page.getByLabel("Contraseña", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Crear cuenta y aceptar" }).click();
  await expect(page.getByText("Invitación aceptada.")).toBeVisible();
}

export async function signIn(page: Page, email: string, password: string, next?: string) {
  await page.goto(next ? `/ingresar?next=${encodeURIComponent(next)}` : "/ingresar");
  await page.getByLabel("Correo electrónico").fill(email);
  await page.getByLabel("Contraseña").fill(password);
  await page.locator("form").getByRole("button", { name: "Ingresar" }).click();
  await page.waitForURL((url) => !url.pathname.startsWith("/ingresar"));
}
