import { admin, ok, send } from "../lib/api.ts";
import { tag } from "../lib/data.ts";
import { mailLink } from "../lib/mailpit.ts";
import { ownerState } from "../lib/owner.ts";
import { expect, inspect, test } from "../lib/test.ts";
import { acceptInvite, signIn } from "../lib/ui.ts";

test("a custom role changes a live session: offline client and private note, then revoked", async ({ actor, customer, ownerApi, playwright }) => {
  test.setTimeout(240_000);
  const run = tag(`crm-${test.info().project.name}`);
  const email = `e2e-${run}@example.test`;
  const password = `synthetic crm passphrase ${run}`;
  const role = `Recepción ${run}`;

  const boss = await actor({ storageState: await ownerState(playwright, (await actor()).page) });
  await boss.page.goto("/admin/roles");
  await boss.page.getByRole("button", { name: "Nuevo rol" }).click();
  await boss.page.getByLabel("Nombre", { exact: true }).fill(role);
  for (const key of ["clients.read.all", "clients.write.all", "clients.notes.read.all", "clients.notes.write.all"]) {
    await boss.page.getByRole("checkbox", { name: `(${key})` }).check();
  }
  await inspect(boss.page, "owner-role-form");
  await boss.page.getByRole("button", { name: "Guardar" }).click();
  await expect(boss.page.getByRole("listitem").filter({ hasText: role })).toContainText("4 permisos");

  await ok(send(ownerApi, "POST", `${admin}/invitations`, { email, roleIds: [] }));
  const staff = await actor();
  await acceptInvite(staff.page, await mailLink(email, "accept-invite"), run, password);
  await signIn(staff.page, email, password, "/admin");
  const clients = async () => (await staff.page.request.get(`/api/v1${admin}/clients`)).status();
  expect(await clients(), "no role, no clients").toBe(403);

  const assign = async (granted: boolean) => {
    await boss.page.goto("/admin/equipo");
    const card = boss.page.getByRole("listitem").filter({ hasText: email }).filter({ has: boss.page.getByRole("button", { name: /^Guardar roles/ }) });
    await card.getByRole("checkbox", { name: role }).setChecked(granted);
    await card.getByRole("button", { name: /^Guardar roles/ }).click();
    await expect(card.getByText("Cambios guardados.")).toBeVisible();
  };
  await assign(true);
  expect(await clients(), "grant applies without signing in again").toBe(200);

  await staff.page.goto("/admin/clientes");
  await staff.page.getByRole("button", { name: "Nuevo cliente" }).click();
  await staff.page.getByLabel("Nombres", { exact: true }).fill("Sin cuenta");
  await staff.page.getByLabel("Apellidos", { exact: true }).fill(run);
  await staff.page.getByRole("button", { name: "Guardar" }).click();
  await staff.page.waitForURL(/\/admin\/clientes\/[0-9a-f-]{36}$/);
  const clientId = new URL(staff.page.url()).pathname.split("/").pop()!;
  const note = `Nota privada sintética ${run}`;
  await staff.page.getByRole("button", { name: "Notas internas" }).click();
  await staff.page.getByLabel("Nota", { exact: true }).fill(note);
  await staff.page.getByRole("button", { name: "Agregar nota" }).click();
  await expect(staff.page.getByRole("listitem").filter({ hasText: note })).toBeVisible();
  await inspect(staff.page, "client-private-note");
  expect(await ok(ownerApi.get(`/api/v1${admin}/clients/${clientId}`))).toMatchObject({ linked: false });
  expect((await customer.api.get(`/api/v1${admin}/clients/${clientId}/notes`)).status(), "customers never read notes").toBe(404);

  await assign(false);
  expect(await clients(), "revocation applies to the same session").toBe(403);
  expect((await staff.page.request.get(`/api/v1${admin}/clients/${clientId}/notes`)).status()).toBe(403);
  staff.allow(403, /\/admin\//);
  await staff.page.reload();
  await expect(staff.page.getByText("Todavía no tenés permisos asignados.")).toBeVisible();
  await expect(staff.page.getByText(note)).toHaveCount(0);
});
