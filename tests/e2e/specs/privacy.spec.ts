import { readFile } from "node:fs/promises";
import { admin, login, me, newApi, ok, send } from "../lib/api.ts";
import { book, createCustomer, PRIVATE_LINE } from "../lib/data.ts";
import { ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { localDay } from "../lib/time.ts";

test("deletion request: identity check, export, then anonymization of a synthetic customer", async ({ actor, catalog, ownerApi, playwright }) => {
  test.setTimeout(240_000);
  const subject = await createCustomer(playwright, `privacy-${test.info().project.name}`);
  const appointment = await book(subject, [catalog.services[1]!.id], catalog.ana.id, localDay(11), "09:00");
  const found = await ok<{ items: { id: string }[] }>(ownerApi.get(`/api/v1${admin}/clients?q=${encodeURIComponent(subject.email)}`));
  const note = `Nota interna sintética ${subject.email}`;
  await ok(send(ownerApi, "POST", `${admin}/clients/${found.items[0]!.id}/notes`, { body: note }));

  const details = `Solicitud sintética ${subject.email}`;
  const own = await actor({ storageState: await subject.api.storageState() });
  await own.page.goto("/cuenta/privacidad");
  await own.page.getByLabel("Tipo de solicitud").selectOption("deletion");
  await own.page.getByLabel(/^Detalle/).fill(details);
  await own.page.getByRole("button", { name: "Enviar solicitud" }).click();
  await expect(own.page.getByText("Solicitud registrada.")).toBeVisible();
  await inspect(own.page, "privacy-request");

  const boss = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
  await boss.page.goto("/admin/privacidad");
  const card = boss.page.getByRole("listitem").filter({ hasText: details });
  await expect(card.getByText("Registrá la verificación de identidad")).toBeVisible();
  await expect(card.getByRole("button", { name: "Descargar datos" })).toHaveCount(0);
  const queue = await ok<{ items: { id: string; details: string | null }[] }>(ownerApi.get(`/api/v1${admin}/privacy-requests?limit=100`));
  const requestId = queue.items.find((r) => r.details === details)!.id;
  const early = await ownerApi.get(`/api/v1${admin}/privacy-requests/${requestId}/export`);
  expect(early.ok(), "no export before the identity check").toBe(false);
  expect(early.status()).toBeLessThan(500);

  await card.getByLabel("Verificación de identidad").selectOption("in_person");
  await card.getByRole("button", { name: "Guardar revisión" }).click();
  const exportButton = card.getByRole("button", { name: "Descargar datos" });
  await expect(exportButton).toBeVisible();
  const [download] = await Promise.all([boss.page.waitForEvent("download"), exportButton.click()]);
  const exported = await readFile(await download.path(), "utf8");
  JSON.parse(exported);
  expect(exported).toContain(subject.email);
  expect(exported).toContain(PRIVATE_LINE);
  expect(exported, "notes only on request").not.toContain(note);
  expect(exported, "no credentials").not.toMatch(/argon2|passwordHash|password_hash/i);

  await card.getByRole("button", { name: "Marcar en revisión" }).click();
  const anonymize = async () => {
    await card.getByRole("button", { name: "Anonimizar persona" }).click();
    await boss.page.getByRole("alertdialog").getByRole("button", { name: "Anonimizar persona" }).click();
  };
  boss.allow(409, /\/anonymize$/);
  await anonymize();
  await expect(card.getByText("El cambio choca con citas existentes."), "upcoming bookings block erasure").toBeVisible();
  await inspect(boss.page, "privacy-anonymize-blocked");

  await ok(send(subject.api, "POST", `${me}/appointments/${appointment.id}/cancel`,
    { expectedVersion: appointment.version, reasonCategory: "other" }, { "idempotency-key": `e2e-privacy-${appointment.id}` }));
  await anonymize();
  await expect(card.getByText("Atendida")).toBeVisible();
  await inspect(boss.page, "privacy-anonymized");

  expect((await subject.api.get("/api/v1/auth/me")).status(), "session revoked").toBe(401);
  const fresh = await newApi(playwright);
  expect((await login(fresh, subject.email, subject.password)).status(), "account closed").toBe(401);
  await fresh.dispose();
  const after = await ok<{ items: unknown[] }>(ownerApi.get(`/api/v1${admin}/clients?status=all&q=${encodeURIComponent(subject.email)}`));
  expect(after.items).toEqual([]);
  await subject.api.dispose();
});
