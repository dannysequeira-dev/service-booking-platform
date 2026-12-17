import { errorCode, me, ok, send } from "../lib/api.ts";
import { availability, book, tag } from "../lib/data.ts";
import { SLUG } from "../lib/env.ts";
import { ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { localDay, utc } from "../lib/time.ts";

test("new terms block new bookings until accepted; history and cancellation stay", async ({ actor, catalog, customer, playwright }) => {
  test.setTimeout(240_000);
  const ids = [catalog.services[1]!.id];
  const day = localDay(9);
  const earlier = await book(customer, ids, catalog.ana.id, day, "09:00");
  const content = `Términos sintéticos de prueba ${tag(test.info().project.name)}. Solo para la demostración local.`;

  const boss = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
  await boss.page.goto("/admin/legal");
  await boss.page.getByLabel("Documento").selectOption("terms");
  await boss.page.getByLabel("Texto", { exact: true }).fill(content);
  await boss.page.getByRole("button", { name: "Crear borrador" }).click();
  const draft = boss.page.getByRole("listitem").filter({ hasText: "Borrador" }).filter({ hasText: "Términos del servicio" }).first();
  await draft.getByText("Editar borrador").click();
  await expect(draft.getByRole("textbox", { name: /^Texto:/ })).toHaveValue(content);
  await inspect(boss.page, "owner-legal-draft");
  await draft.getByRole("button", { name: "Publicar" }).click();
  await boss.page.getByRole("alertdialog").getByRole("button", { name: "Publicar" }).click();
  await expect.poll(async () =>
    (await ok<{ content: string }[]>(customer.api.get(`/api/v1/b/${SLUG}/legal/documents?kind=terms&locale=es-CR`)))[0]!.content).toBe(content);

  const offer = await availability(customer.api, ids, catalog.ana.id, day);
  const slot = offer.slots.find((s) => s.startAt.startsWith(utc(day, "14:00")))!;
  const refused = await send(customer.api, "POST", `${me}/appointments`,
    { serviceIds: ids, professionalId: catalog.ana.id, startAt: slot.startAt, quoteFingerprint: offer.quoteFingerprint },
    { "idempotency-key": `e2e-legal-${earlier.id}` });
  expect(refused.status()).toBe(403);
  expect(await errorCode(refused)).toBe("LEGAL_REQUIRED");

  const { page } = await actor({ storageState: await customer.api.storageState() });
  await page.goto("/cuenta/citas");
  await expect(page.getByRole("heading", { name: "Hay una versión nueva de los documentos legales" })).toBeVisible();
  await expect(page.getByRole("listitem").filter({ hasText: catalog.ana.name }).first(), "history stays").toBeVisible();
  await inspect(page, "legal-reaccept");

  await page.goto("/reservar");
  await page.getByRole("checkbox", { name: catalog.services[1]!.name }).check();
  await page.getByRole("button", { name: "Continuar" }).click();
  await page.getByRole("radio", { name: new RegExp(catalog.ana.name) }).check();
  await page.getByRole("button", { name: "Continuar" }).click();
  await page.getByLabel("Fecha").fill(day);
  await page.locator(`.app-slot:has(time[datetime^="${utc(day, "14:00")}"])`).click();
  await page.getByRole("button", { name: "Continuar" }).click();
  const confirm = page.getByRole("button", { name: "Confirmar cita" });
  await expect(confirm).toBeDisabled();
  await inspect(page, "booking-legal-blocked");

  // Cancelling an existing appointment never depends on accepting.
  await ok(send(customer.api, "POST", `${me}/appointments/${earlier.id}/cancel`,
    { expectedVersion: earlier.version, reasonCategory: "other" }, { "idempotency-key": `e2e-legal-cancel-${earlier.id}` }));

  for (const name of [/Acepto los términos/, /Leí el aviso/, /Consiento/]) await page.getByRole("checkbox", { name }).check();
  await page.getByRole("button", { name: "Aceptar documentos" }).click();
  await expect(confirm).toBeEnabled();
  await confirm.click();
  await expect(page.getByRole("heading", { name: "Cita confirmada" })).toBeVisible();
});
