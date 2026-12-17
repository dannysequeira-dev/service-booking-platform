import { errorCode, me, send } from "../lib/api.ts";
import { availability, PRIVATE_LINE, tag } from "../lib/data.ts";
import { mail, mailLink } from "../lib/mailpit.ts";
import { ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { localDay, utc } from "../lib/time.ts";
import { signIn } from "../lib/ui.ts";

test("customer registers, verifies, books several services; owner sees the booking and its buffer", async ({ actor, catalog, playwright }) => {
  test.setTimeout(240_000);
  const { page, allow } = await actor();
  const run = tag(test.info().project.name);
  const email = `e2e-web-${run}@example.test`;
  const password = `synthetic web passphrase ${run}`;

  await page.goto("/registro");
  await page.getByLabel("Nombres", { exact: true }).fill("Persona");
  await page.getByLabel("Apellidos", { exact: true }).fill(run);
  await page.getByLabel("Correo electrónico").fill(email);
  await page.getByLabel("Contraseña", { exact: true }).fill(password);
  await page.getByLabel("Teléfono con WhatsApp").fill("+50680000002");
  await page.getByLabel("Dirección", { exact: true }).fill(PRIVATE_LINE);
  await expect(page.getByRole("checkbox", { name: /WhatsApp/ }), "WhatsApp consent is opt-in").not.toBeChecked();
  for (const name of [/Acepto los términos/, /Leí el aviso/, /Consiento/]) {
    await expect(page.getByRole("checkbox", { name })).not.toBeChecked();
    await page.getByRole("checkbox", { name }).check();
  }
  await inspect(page, "register");
  await page.getByRole("button", { name: "Crear cuenta" }).click();
  await expect(page.getByText("Si los datos son válidos")).toBeVisible();

  const link = await mailLink(email, "verify-email");
  await page.goto(link);
  await page.getByRole("button", { name: "Verificar mi correo" }).click();
  await expect(page.getByText("Este campo es obligatorio.")).toBeVisible();
  // The mailbox link with a wrong password must not verify the account.
  allow(422, /\/auth\/verify-email$/);
  allow(401, /\/auth\/verify-email$/);
  await page.getByLabel("Contraseña").fill("synthetic wrong passphrase");
  const refused = page.waitForResponse(/\/auth\/verify-email$/);
  await page.getByRole("button", { name: "Verificar mi correo" }).click();
  expect((await refused).ok()).toBe(false);
  await expect(page.getByText("Correo verificado")).toHaveCount(0);
  await page.getByLabel("Contraseña").fill(password);
  await page.getByRole("button", { name: "Verificar mi correo" }).click();
  await expect(page.getByText("Correo verificado")).toBeVisible();

  await signIn(page, email, password);
  await page.goto("/reservar");
  for (const service of catalog.services) await page.getByRole("checkbox", { name: service.name }).check();
  await inspect(page, "booking-1-services");
  await page.getByRole("button", { name: "Continuar" }).click();

  const ana = page.getByRole("radio", { name: new RegExp(catalog.ana.name) });
  const leo = page.getByRole("radio", { name: new RegExp(catalog.leo.name) });
  await expect(ana).toHaveAccessibleName(/180 min/);
  await expect(leo).toHaveAccessibleName(/165 min/);
  await expect(page.getByRole("radio", { name: new RegExp(catalog.sole.name) }), "offers only one of the three").toHaveCount(0);
  await inspect(page, "booking-2-professional");
  await ana.check();
  await page.getByRole("button", { name: "Continuar" }).click();

  const day = localDay(3);
  await page.getByLabel("Fecha").fill(day);
  const slot = page.locator(`.app-slot:has(time[datetime^="${utc(day, "09:00")}"])`);
  await slot.click();
  await expect(slot).toHaveAttribute("aria-pressed", "true");
  await inspect(page, "booking-3-time");
  await page.getByRole("button", { name: "Continuar" }).click();
  await expect(page.getByText("Reservamos 30 min adicionales de preparación después de tu cita.")).toBeVisible();
  await expect(page.getByRole("definition").filter({ hasText: "180 min" })).toBeVisible();
  await inspect(page, "booking-4-confirm");
  await page.getByRole("button", { name: "Confirmar cita" }).click();
  await expect(page.getByRole("heading", { name: "Cita confirmada" })).toBeVisible();
  await inspect(page, "booking-5-done");

  const confirmation = await mail(email, /cita/i);
  expect(confirmation.Text).toContain(catalog.ana.name);
  for (const secret of [PRIVATE_LINE, "+50680000002"]) expect(confirmation.Text, "no private data in mail").not.toContain(secret);

  await page.getByRole("link", { name: "Ver la cita" }).click();
  await expect(page.getByText(catalog.ana.name)).toBeVisible();
  await inspect(page, "my-appointment");
  const appointmentId = new URL(page.url()).pathname.split("/").pop()!;

  // The same hour is gone for everyone, and forcing it through the API is refused.
  const serviceIds = catalog.services.map((s) => s.id);
  const after = await availability(page.request, serviceIds, catalog.ana.id, day);
  expect(after).toMatchObject({ totalServiceMinutes: 180, bufferMinutes: 30 });
  expect(after.slots.map((s) => s.startAt.slice(0, 16))).not.toContain(utc(day, "09:00"));
  const forced = await send(page.request, "POST", `${me}/appointments`,
    { serviceIds, professionalId: catalog.ana.id, startAt: `${utc(day, "09:00")}:00Z`, quoteFingerprint: after.quoteFingerprint },
    { "idempotency-key": `e2e-forced-${run}` });
  expect(forced.status()).toBe(409);
  expect(await errorCode(forced)).toBe("SLOT_UNAVAILABLE");

  const staff = await actor({ storageState: await ownerState(playwright, page) });
  await staff.page.goto("/admin/agenda");
  await staff.page.getByLabel("Fecha").fill(day);
  await staff.page.getByLabel("Profesional", { exact: true }).selectOption({ label: catalog.ana.name });
  if (test.info().project.name === "desktop") {
    const block = staff.page.getByRole("button", { name: new RegExp(`Persona ${run}`) });
    await expect(block).toHaveAccessibleName(/Margen protegido · 30 min · hasta .*12:30/);
    const service = (await block.locator(".app-block-service").boundingBox())!;
    const buffer = block.locator(".app-buffer");
    const bufferBox = (await buffer.boundingBox())!;
    expect(await buffer.evaluate((el) => getComputedStyle(el).borderTopStyle), "buffer is visually distinct").toBe("dashed");
    expect(Math.abs(bufferBox.y - (service.y + service.height)), "buffer starts where the service ends").toBeLessThanOrEqual(2);
    expect(bufferBox.height / service.height, "30 of 180 minutes").toBeCloseTo(1 / 6, 1);
    await inspect(staff.page, "agenda-day");
    await staff.page.getByRole("button", { name: "Semana" }).click();
    await expect(block).toBeVisible();
    await inspect(staff.page, "agenda-week");
    await staff.page.getByRole("button", { name: "Lista" }).click();
  }
  const row = staff.page.getByRole("listitem").filter({ hasText: `Persona ${run}` });
  await expect(row).toContainText(/Margen protegido · 30 min · hasta .*12:30/);
  await expect(row).toContainText(catalog.services[0]!.name);
  await inspect(staff.page, "agenda-list");
  await row.getByRole("button", { name: /Detalle de la cita/ }).click();
  const sheet = staff.page.getByRole("dialog");
  await expect(sheet).toContainText(appointmentId);
  await expect(sheet, "address stays out of the agenda").not.toContainText(PRIVATE_LINE);
  await expect(sheet.getByRole("button", { name: "Marcar completada" }), "no outcome before the start").toHaveCount(0);
  await inspect(staff.page, "agenda-detail");
});
