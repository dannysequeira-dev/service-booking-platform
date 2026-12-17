import { admin, ok, send } from "../lib/api.ts";
import { availability, createProfessional, tag } from "../lib/data.ts";
import { ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { localDay, utc } from "../lib/time.ts";

test("owner books for a client from the agenda and cancels it", async ({ actor, catalog, customer, ownerApi, playwright }) => {
  const { page } = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
  const day = localDay(6);

  await page.goto("/admin/agenda");
  await page.getByLabel("Fecha").fill(day);
  await page.getByRole("button", { name: "Nueva cita" }).click();
  const sheet = page.getByRole("dialog");
  await sheet.getByLabel("Buscar cliente por nombre, correo o teléfono").fill(customer.email);
  await sheet.getByRole("button", { name: "Buscar", exact: true }).click();
  await sheet.getByRole("radio", { name: new RegExp(customer.name) }).check();
  await sheet.getByRole("checkbox", { name: catalog.services[1]!.name }).check();
  await sheet.getByRole("radio", { name: new RegExp(catalog.leo.name) }).check();
  await sheet.locator(`.app-slot:has(time[datetime^="${utc(day, "14:00")}"])`).click();
  await inspect(page, "staff-booking");
  await sheet.getByRole("button", { name: "Crear cita" }).click();

  // Leo: 30 minutes of service, then the buffer until 15:00.
  const detail = page.getByRole("dialog").filter({ hasText: "Referencia" });
  await expect(detail).toContainText(customer.name);
  await expect(detail).toContainText(/Margen protegido · 30 min · hasta .*(15:00|3:00)/);
  const free = async () =>
    (await availability(ownerApi, [catalog.services[1]!.id], catalog.leo.id, day)).slots.map((s) => s.startAt.slice(0, 16));
  expect(await free()).not.toContain(utc(day, "14:30"));
  expect(await free()).toContain(utc(day, "15:00"));

  await detail.getByRole("button", { name: "Cancelar cita" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Cancelar cita" }).click();
  await expect(page.getByText("Cita cancelada.")).toBeVisible();
  expect(await free(), "cancellation releases service and buffer").toContain(utc(day, "14:00"));
});

test("owner records the outcome of a started appointment and the buffer stays blocked", async ({ actor, catalog, customer, ownerApi, playwright }) => {
  test.skip(test.info().project.name !== "desktop", "waits for a real start time; once is enough");
  test.setTimeout(540_000);
  // No clock is faked and no row is edited: book the next 5-minute slot and wait for it to start.
  const settings = () => ok<{ version: number; leadMinutes: number; slotStepMinutes: number }>(ownerApi.get(`/api/v1${admin}/settings`));
  const original = await settings();
  const patch = async (values: { leadMinutes: number; slotStepMinutes: number }) =>
    ok(send(ownerApi, "PATCH", `${admin}/settings`, { ...values, version: (await settings()).version }));
  await patch({ leadMinutes: 0, slotStepMinutes: 5 });
  try {
    const services = [catalog.services[1]!];
    const pro = await createProfessional(ownerApi, `Ahora ${tag("now")}`, services, [5], [["00:00", "24:00"]]);
    const day = localDay(0);
    const ids = [services[0]!.id];
    let offer = await availability(ownerApi, ids, pro.id, day);
    if (offer.slots.length === 0) offer = await availability(ownerApi, ids, pro.id, localDay(1));
    const slot = offer.slots[0]!;
    const clients = await ok<{ items: { id: string }[] }>(ownerApi.get(`/api/v1${admin}/clients?q=${encodeURIComponent(customer.email)}`));
    const { id } = await ok<{ id: string }>(send(ownerApi, "POST", `${admin}/appointments`,
      { clientId: clients.items[0]!.id, serviceIds: ids, professionalId: pro.id, startAt: slot.startAt, quoteFingerprint: offer.quoteFingerprint },
      { "idempotency-key": `e2e-now-${pro.id}` }));

    const { page } = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
    await page.waitForTimeout(Math.max(0, Date.parse(slot.startAt) - Date.now()) + 2_000);
    await page.goto(`/admin/agenda?cita=${id}`);
    const sheet = page.getByRole("dialog");
    await sheet.getByRole("button", { name: "Marcar completada" }).click();
    await page.getByRole("alertdialog").getByRole("button", { name: "Marcar completada" }).click();
    await expect(page.getByText("Resultado registrado.")).toBeVisible();
    await expect(sheet).toContainText("Completada");
    await expect(sheet).toContainText("Margen protegido");
    await inspect(page, "outcome-completed");

    const stored = await ok<{ status: string; blockedUntilAt: string }>(ownerApi.get(`/api/v1${admin}/appointments/${id}`));
    expect(stored.status).toBe("completed");
    expect(Date.parse(stored.blockedUntilAt)).toBe(Date.parse(slot.blockedUntilAt));
    const after = await availability(ownerApi, ids, pro.id, localDay(0));
    for (const s of after.slots) {
      expect(Date.parse(s.startAt), "completion releases nothing early").toBeGreaterThanOrEqual(Date.parse(slot.blockedUntilAt));
    }
  } finally {
    await patch({ leadMinutes: original.leadMinutes, slotStepMinutes: original.slotStepMinutes });
  }
});
