import type { APIRequestContext } from "@playwright/test";
import { admin, mutationHeaders, ok, pub } from "../lib/api.ts";
import { tag } from "../lib/data.ts";
import { ownerState } from "../lib/owner.ts";
import { png } from "../lib/png.ts";
import { expect, inspect, test } from "../lib/test.ts";

test("owner accepts the invitation and sets up service, professional, photo, durations and hours", async ({ actor, playwright, request }) => {
  test.setTimeout(240_000);
  // On a fresh stack this is the bootstrap + Mailpit invitation + acceptance in this viewport.
  const first = await actor();
  const storageState = await ownerState(playwright, first.page);
  const { page } = await actor({ storageState });

  const run = tag(`ui-${test.info().project.name}`);
  const service = `Manicura con esmaltado semipermanente y diseño ${run}`;
  await page.goto("/admin/servicios");
  await page.getByRole("button", { name: "Nuevo servicio" }).click();
  await page.getByLabel("Nombre", { exact: true }).fill(service);
  await page.getByLabel("Duración de referencia (minutos)").fill("60");
  await page.getByRole("button", { name: "Guardar" }).click();
  await expect(page.getByRole("listitem").filter({ hasText: service })).toBeVisible();
  await inspect(page, "owner-services");

  const name = `Profesional ${run}`;
  await page.goto("/admin/profesionales");
  await page.getByRole("button", { name: "Nuevo perfil" }).click();
  await page.getByLabel("Nombre público").fill(name);
  await page.getByLabel("Presentación").fill("Perfil sintético creado desde la interfaz.");
  await page.getByRole("checkbox", { name: "La persona autorizó publicar su perfil" }).check();
  await page.getByRole("checkbox", { name: "Publicar en la reserva en línea" }).check();
  await page.getByRole("button", { name: "Guardar", exact: true }).click();

  await page.getByLabel("Elegir foto").setInputFiles({ name: "synthetic.png", mimeType: "image/png", buffer: png() });
  await expect(page.getByRole("button", { name: "Subir foto" }), "upload needs photo consent").toBeDisabled();
  await page.getByRole("checkbox", { name: "La persona autorizó el uso de esta foto" }).check();
  await page.getByRole("button", { name: "Subir foto" }).click();
  await expect(page.getByText("Foto guardada.")).toBeVisible();

  await page.getByRole("checkbox", { name: `Ofrece ${service}`, exact: true }).check();
  await page.getByLabel(`Minutos (${service})`, { exact: true }).fill("50");
  await page.getByRole("button", { name: "Guardar servicios" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Cambios guardados." }).last()).toBeVisible();
  await inspect(page, "owner-professional-editor");

  await page.goto("/admin/horarios");
  await page.getByLabel("Profesional", { exact: true }).selectOption({ label: name });
  for (const day of ["Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado", "Domingo"]) {
    await page.getByRole("button", { name: `Agregar tramo el ${day.toLowerCase()}` }).click();
    await page.getByLabel(`${day}: desde (tramo 1)`).fill("09:00");
    await page.getByLabel(`${day}: hasta (tramo 1)`).fill("18:00");
  }
  const saved = page.waitForResponse((r) => r.url().endsWith("/weekly-hours"));
  const reloaded = page.waitForResponse((r) => r.url().endsWith("/schedule"));
  await page.getByRole("button", { name: "Guardar semana" }).click();
  expect((await saved).ok()).toBe(true);
  await reloaded;
  // The confirmation must survive the reload that follows a save, so give the re-render time to land.
  await page.waitForTimeout(500);
  // Soft: the rest of the journey does not depend on the message.
  await expect.soft(page.getByRole("status").filter({ hasText: "Cambios guardados." }), "saving the week is confirmed on screen").toBeVisible({ timeout: 5_000 });
  await inspect(page, "owner-schedule");

  // What the public now sees, with no session.
  const services = await ok<{ id: string; name: string }[]>(request.get(`/api/v1${pub}/services`));
  const serviceId = services.find((s) => s.name === service)!.id;
  const found = await ok<{ id: string; displayName: string; photoUrl: string; totalServiceMinutes: number }[]>(
    request.get(`/api/v1${pub}/professionals?serviceIds=${serviceId}`));
  expect(found).toHaveLength(1);
  expect(found[0]).toMatchObject({ displayName: name, totalServiceMinutes: 50 });
  const photo = await request.get(found[0]!.photoUrl);
  expect(photo.status()).toBe(200);
  expect(photo.headers()["content-type"]).toMatch(/^image\/(png|jpeg|webp)/);

  // Negative uploads, straight at the API.
  const upload = async (api: APIRequestContext, buffer: Buffer, fileName: string, mimeType: string) =>
    (await api.post(`/api/v1${admin}/professionals/${found[0]!.id}/photo`, {
      headers: await mutationHeaders(api),
      multipart: { photoConsent: "true", file: { name: fileName, mimeType, buffer } },
    })).status();
  const svg = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>');
  expect(await upload(page.request, svg, "x.svg", "image/svg+xml"), "SVG").toBe(422);
  expect(await upload(page.request, svg, "x.png", "image/png"), "SVG disguised as PNG").toBe(422);
  expect([401, 403], "anonymous upload").toContain(await upload(request, png(8, 8), "a.png", "image/png"));
});
