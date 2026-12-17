import { admin, errorCode, login, me, newApi, ok, send } from "../lib/api.ts";
import { availability, book, createCustomer } from "../lib/data.ts";
import { mailLink } from "../lib/mailpit.ts";
import { ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { localDay, utc } from "../lib/time.ts";

test("customer reschedules and then cancels their own appointment", async ({ actor, catalog, customer }) => {
  const ids = [catalog.services[1]!.id];
  const day = localDay(8);
  const free = async (professionalId: string) =>
    (await availability(customer.api, ids, professionalId, day)).slots.map((s) => s.startAt.slice(0, 16));
  const { id, version } = await book(customer, ids, catalog.ana.id, day, "09:00");

  const { page } = await actor({ storageState: await customer.api.storageState() });
  await page.goto(`/cuenta/citas/${id}`);
  await page.getByRole("link", { name: "Reprogramar" }).click();
  await page.getByRole("radio", { name: new RegExp(catalog.leo.name) }).check();
  await page.getByRole("button", { name: "Continuar" }).click();
  await page.getByLabel("Fecha").fill(day);
  await page.locator(`.app-slot:has(time[datetime^="${utc(day, "15:00")}"])`).click();
  await page.getByRole("button", { name: "Continuar" }).click();
  await inspect(page, "reschedule-confirm");
  await page.getByRole("button", { name: "Confirmar cambio" }).click();
  await expect(page.getByRole("heading", { name: "Cita reprogramada" })).toBeVisible();
  expect(await free(catalog.ana.id), "old time released").toContain(utc(day, "09:00"));
  expect(await free(catalog.leo.id), "new time taken").not.toContain(utc(day, "15:00"));

  const stale = await send(customer.api, "POST", `${me}/appointments/${id}/cancel`,
    { expectedVersion: version, reasonCategory: "other" }, { "idempotency-key": `e2e-stale-${id}` });
  expect(stale.status(), "stale version").toBe(409);
  expect(await errorCode(stale)).toBe("VERSION_CONFLICT");

  await page.getByRole("link", { name: "Ver la cita" }).click();
  await page.getByRole("button", { name: "Cancelar cita" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Cancelar cita" }).click();
  await expect(page.getByText("Cita cancelada.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Cancelar cita" })).toHaveCount(0);
  await inspect(page, "appointment-cancelled");
  expect(await free(catalog.leo.id), "cancellation releases the time").toContain(utc(day, "15:00"));
});

test("password reset by mail is generic, single use and revokes the open session", async ({ actor, playwright }) => {
  const account = await createCustomer(playwright, `reset-${test.info().project.name}`);
  const old = await actor({ storageState: await account.api.storageState() });
  await old.page.goto("/cuenta/perfil");
  await expect(old.page.getByLabel("Nombres", { exact: true })).toBeVisible();

  const { page, allow } = await actor();
  for (const email of ["nobody-e2e-reset@example.test", account.email]) {
    await page.goto("/forgot-password");
    await page.getByLabel("Correo electrónico").fill(email);
    await page.getByRole("button", { name: "Enviar instrucciones" }).click();
    await expect(page.getByText("Si el correo corresponde a una cuenta")).toBeVisible();
  }
  const link = await mailLink(account.email, "reset-password");
  const password = `${account.password} changed`;
  await page.goto(link);
  await page.getByLabel("Contraseña nueva").fill(password);
  await inspect(page, "reset-password");
  await page.getByRole("button", { name: "Cambiar contraseña" }).click();
  await expect(page.getByText("Contraseña actualizada.")).toBeVisible();

  expect((await account.api.get("/api/v1/auth/me")).status(), "old session").toBe(401);
  old.allow(401, /^\/api\/v1\//);
  await old.page.reload();
  await expect(old.page.getByText("Tu sesión no está activa.")).toBeVisible();

  allow(422, /\/auth\/reset-password$/);
  allow(401, /\/auth\/reset-password$/);
  await page.goto("/ingresar");
  await page.goto(link);
  await page.getByLabel("Contraseña nueva").fill(`${password} again`);
  const reused = page.waitForResponse(/\/auth\/reset-password$/);
  await page.getByRole("button", { name: "Cambiar contraseña" }).click();
  expect((await reused).ok(), "the link works once").toBe(false);
  await expect(page.getByText("Contraseña actualizada.")).toHaveCount(0);

  const fresh = await newApi(playwright);
  expect((await login(fresh, account.email, account.password)).status(), "old password").toBe(401);
  expect((await login(fresh, account.email, password)).status(), "new password").toBeLessThan(300);
  await fresh.dispose();
  await account.api.dispose();
});

test("WhatsApp (fake driver): opt-in, staff verification, simulated confirmation, revocation", async ({ actor, catalog, customer, ownerApi, playwright }) => {
  const settings = await ok<{ whatsappEnabled: boolean }>(ownerApi.get(`/api/v1${admin}/settings`));
  test.skip(!settings.whatsappEnabled, "this stack does not use WhatsApp");
  const ids = [catalog.services[1]!.id];
  const day = localDay(10);
  type Job = { appointmentId: string | null; channel: string; eventType: string; status: string };
  const jobs = async (appointmentId: string) =>
    (await ok<{ items: Job[] }>(ownerApi.get(`/api/v1${admin}/notifications?limit=100`)))// A booking also queues its reminder, which stays queued until its time.
      .items.filter((j) => j.appointmentId === appointmentId && j.eventType !== "appointment.reminder");
  const settled = async (appointmentId: string, channel: string) => {
    let status = "";
    await expect.poll(async () => {
      status = (await jobs(appointmentId)).find((j) => j.channel === channel)?.status ?? "";
      return !["", "queued", "processing"].includes(status);
    }, { timeout: 60_000 }).toBe(true);
    return status;
  };

  const own = await actor({ storageState: await customer.api.storageState() });
  await own.page.goto("/cuenta/perfil");
  await own.page.getByRole("button", { name: "Activar avisos" }).click();
  await expect(own.page.getByText("Recibís avisos de tus citas por WhatsApp.")).toBeVisible();
  await inspect(own.page, "profile-whatsapp");

  const unverified = await book(customer, ids, catalog.ana.id, day, "09:00");
  expect(await settled(unverified.id, "whatsapp"), "opt-in alone does not send").toBe("skipped");

  const found = await ok<{ items: { id: string }[] }>(ownerApi.get(`/api/v1${admin}/clients?q=${encodeURIComponent(customer.email)}`));
  const staff = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
  await staff.page.goto(`/admin/clientes/${found.items[0]!.id}`);
  await staff.page.getByRole("button", { name: "Contacto" }).click();
  await staff.page.getByRole("checkbox", { name: /Comprobé que/ }).check();
  await staff.page.getByRole("button", { name: "Marcar número verificado" }).click();
  await expect(staff.page.getByText("Número verificado")).toBeVisible();
  await inspect(staff.page, "client-whatsapp-verified");

  const verified = await book(customer, ids, catalog.ana.id, day, "11:00");
  expect(await settled(verified.id, "whatsapp")).toBe("sent");
  await staff.page.goto("/admin/notificaciones");
  await expect(staff.page.getByText("WhatsApp (simulado)").first()).toBeVisible();
  await expect.soft(staff.page.getByText("Cita confirmada · WhatsApp (simulado)").first(), "event names are translated").toBeVisible({ timeout: 5_000 });
  await inspect(staff.page, "notifications");

  await own.page.getByRole("button", { name: "Dejar de recibir" }).click();
  await expect(own.page.getByText("No recibís avisos por WhatsApp.")).toBeVisible();
  const revoked = await book(customer, ids, catalog.ana.id, day, "14:00");
  expect(await settled(revoked.id, "email")).toBe("sent");
  expect((await jobs(revoked.id)).filter((j) => j.channel === "whatsapp" && j.status !== "skipped" && j.status !== "cancelled")).toEqual([]);
});
