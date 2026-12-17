import type { APIRequestContext } from "@playwright/test";
import { admin, errorCode, me, newApi, ok, send } from "../lib/api.ts";
import { availability, tag } from "../lib/data.ts";
import { env } from "../lib/env.ts";
import { mailLink } from "../lib/mailpit.ts";
import { ensureOwner, ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { localDay } from "../lib/time.ts";
import { acceptInvite, signIn } from "../lib/ui.ts";

const READS = ["appointments", "clients", "services", "professionals", "members", "roles", "invitations", "settings", "audit", "notifications", "closures"];

async function statuses(api: APIRequestContext, paths: string[]) {
  const result: Record<string, number> = {};
  for (const path of paths) result[path] = (await api.get(`/api/v1${admin}/${path}`)).status();
  return result;
}

const all = (paths: string[], status: number) => Object.fromEntries(paths.map((p) => [p, status]));

test("anonymous visitors and customers are refused in the panel and the admin API", async ({ actor, customer, playwright }) => {
  const anonymous = await newApi(playwright);
  expect(await statuses(anonymous, READS)).toEqual(all(READS, 401));
  await anonymous.dispose();

  // contracts/api.md: non-members get NOT_FOUND, so the panel does not disclose itself.
  expect(await statuses(customer.api, READS)).toEqual(all(READS, 404));
  const write = await send(customer.api, "POST", `${admin}/services`, { name: `Intruso ${customer.name}` });
  expect(write.status()).toBe(404);
  expect(await errorCode(write)).toBe("NOT_FOUND");

  // A valid session alone is not enough to mutate: CSRF token and exact Origin are required.
  const profile = `/api/v1${me}/preferences/whatsapp`;
  expect((await customer.api.put(profile, { data: { granted: false }, headers: { origin: new URL(env.baseUrl).origin } })).status(), "no CSRF token").toBe(403);
  expect((await send(customer.api, "PUT", `${me}/preferences/whatsapp`, { granted: false }, { origin: "https://evil.example" })).status(), "foreign origin").toBe(403);
  expect((await customer.api.get(`/api/v1/b/other-business/admin/clients`)).status()).toBe(404);

  const { page } = await actor();
  await signIn(page, customer.email, customer.password);
  for (const path of ["/admin", "/admin/agenda", "/admin/clientes"]) {
    await page.goto(path);
    await expect(page.getByText("Tu cuenta no tiene acceso al panel de este negocio.")).toBeVisible();
  }
  await inspect(page, "customer-refused");
});

test("a professional invited with a limited role sees only their own scope", async ({ actor, catalog, customer, ownerApi, playwright }) => {
  test.setTimeout(240_000);
  const run = tag(`staff-${test.info().project.name}`);
  const email = `e2e-${run}@example.test`;
  const password = `synthetic staff passphrase ${run}`;

  const boss = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
  await boss.page.goto("/admin/equipo");
  await boss.page.getByLabel("Correo de la persona invitada").fill(email);
  await boss.page.locator("form").getByRole("checkbox", { name: "Profesional", exact: true }).check();
  await boss.page.getByRole("button", { name: "Enviar invitación" }).click();
  await expect(boss.page.getByText("Invitación enviada.")).toBeVisible();

  const staff = await actor();
  await acceptInvite(staff.page, await mailLink(email, "accept-invite"), run, password);
  // Arrive the way the panel link does; the default landing page has its own test below.
  await signIn(staff.page, email, password, "/admin");

  // Someone else's appointment: a customer booking with a professional not linked to this member.
  const ids = [catalog.services[1]!.id];
  const offer = await availability(customer.api, ids, catalog.sole.id, localDay(7));
  const foreign = await ok<{ id: string }>(send(customer.api, "POST", `${me}/appointments`,
    { serviceIds: ids, professionalId: catalog.sole.id, startAt: offer.slots[0]!.startAt, quoteFingerprint: offer.quoteFingerprint },
    { "idempotency-key": `e2e-rbac-${run}` }));

  const api = staff.page.request;
  const forbidden = ["members", "roles", "invitations", "settings", "audit", "notifications"];
  expect(await statuses(api, forbidden)).toEqual(all(forbidden, 403));
  expect((await send(api, "POST", `${admin}/services`, { name: `Intruso ${run}` })).status()).toBe(403);
  expect((await send(api, "PUT", `${admin}/closures/${localDay(20)}`, { reason: "x" })).status()).toBe(403);
  expect((await api.get(`/api/v1${admin}/appointments/${foreign.id}`)).status(), "guessed appointment id").toBeGreaterThanOrEqual(403);
  const listed = await ok<{ items: { id: string }[] }>(api.get(`/api/v1${admin}/appointments`));
  expect(listed.items.map((a) => a.id)).not.toContain(foreign.id);
  const clients = await ok<{ items: unknown[] }>(api.get(`/api/v1${admin}/clients?q=${encodeURIComponent(customer.email)}`));
  expect(clients.items, "unassigned client is not searchable").toEqual([]);
  expect((await ownerApi.get(`/api/v1${admin}/appointments/${foreign.id}`)).status()).toBe(200);

  await staff.page.goto("/admin/agenda");
  const nav = staff.page.locator(".app-admin");
  await expect(staff.page.getByRole("heading", { name: "Agenda" })).toBeVisible();
  for (const hidden of ["Equipo", "Roles", "Avisos", "Configuración"]) await expect(nav.getByRole("link", { name: hidden, exact: true })).toHaveCount(0);
  await inspect(staff.page, "staff-agenda");
  await staff.page.goto("/admin/equipo");
  await expect(staff.page.getByText("No tenés permiso para ver esta sección.")).toBeVisible();
  await staff.page.goto("/admin/roles");
  await expect(staff.page.getByText("No tenés permiso para ver esta sección.")).toBeVisible();
});

test("a member without a customer profile lands on a working page after signing in", async ({ actor, playwright }) => {
  const { page } = await actor();
  const owner = await ensureOwner(playwright, page);
  await signIn(page, owner.email, owner.password);
  await page.waitForLoadState("networkidle");
  await expect(page.getByRole("alert").filter({ hasText: /No tenés permiso|Algo falló/ })).toHaveCount(0);
});
