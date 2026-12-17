import type { APIRequestContext } from "@playwright/test";
import { admin, login, me, newApi, ok, pub, send, type Playwright } from "./api.ts";
import { SLUG } from "./env.ts";
import { mailLink } from "./mailpit.ts";
import { utc } from "./time.ts";

export const tag = (project: string) => `${project}-${Date.now().toString(36)}${Math.floor(Math.random() * 1000)}`;

export interface Catalog {
  services: { id: string; name: string }[];
  /** 60 + 45 + 75, one 08:00-19:00 interval every day. */
  ana: { id: string; name: string };
  /** 45 + 30 + 90, lunch 12:00-13:00. */
  leo: { id: string; name: string };
  /** Offers only the second service. */
  sole: { id: string; name: string };
}

export async function createProfessional(api: APIRequestContext, name: string, services: { id: string }[], minutes: (number | null)[], intervals: [string, string][]) {
  const created = await ok<{ id: string }>(send(api, "POST", `${admin}/professionals`, {
    publicDisplayName: name, bio: "Perfil sintético de prueba.", publicProfilePublished: true, publicationAuthorized: true,
  }));
  await ok(send(api, "PUT", `${admin}/professionals/${created.id}/services`, services.flatMap((s, i) =>
    minutes[i] ? [{ serviceId: s.id, active: true, durationMinutes: minutes[i], priceMinor: null, currency: null }] : [])));
  const schedule = await ok<{ version: number }>(api.get(`/api/v1${admin}/professionals/${created.id}/schedule`));
  await ok(send(api, "PUT", `${admin}/professionals/${created.id}/weekly-hours`, {
    expectedVersion: schedule.version,
    days: [1, 2, 3, 4, 5, 6, 7].map((weekday) => ({ weekday, intervals: intervals.map(([from, to]) => ({ from, to })) })),
  }));
  return { id: created.id, name };
}

export async function createCatalog(api: APIRequestContext, project: string): Promise<Catalog> {
  const run = tag(project);
  const services: Catalog["services"] = [];
  for (const [base, duration] of [["Uñas", 60], ["Corte", 45], ["Tinte", 75]] as const) {
    const name = `${base} ${run}`;
    const { id } = await ok<{ id: string }>(send(api, "POST", `${admin}/services`, {
      name, description: "Servicio sintético", defaultDurationMinutes: duration, priceMinor: null,
    }));
    services.push({ id, name });
  }
  const ana = await createProfessional(api, `Ana ${run}`, services, [60, 45, 75], [["08:00", "19:00"]]);
  const leo = await createProfessional(api, `Leo ${run}`, services, [45, 30, 90], [["08:00", "12:00"], ["13:00", "19:00"]]);
  const sole = await createProfessional(api, `Sole ${run}`, services, [null, 30, null], [["08:00", "19:00"]]);
  return { services, ana, leo, sole };
}

export interface Slot {
  startAt: string;
  serviceEndAt: string;
  blockedUntilAt: string;
}

export interface Availability {
  quoteFingerprint: string;
  totalServiceMinutes: number;
  bufferMinutes: number;
  slots: Slot[];
}

export const availability = (api: APIRequestContext, serviceIds: string[], professionalId: string, day: string) =>
  ok<Availability>(api.get(`/api/v1${pub}/availability?serviceIds=${serviceIds.join(",")}&professionalId=${professionalId}&fromLocalDate=${day}&toLocalDate=${day}`));

export interface Customer {
  api: APIRequestContext;
  email: string;
  password: string;
  name: string;
}

export const PRIVATE_LINE = "Calle sintética privada 742";

/** API registration + Mailpit verification, for tests that only need an existing customer. */
export async function createCustomer(playwright: Playwright, project: string): Promise<Customer> {
  const api = await newApi(playwright);
  const run = tag(project);
  const email = `e2e-customer-${run}@example.test`;
  const password = `synthetic customer passphrase ${run}`;
  const document = async (kind: string) =>
    (await ok<{ id: string }[]>(api.get(`/api/v1/b/${SLUG}/legal/documents?kind=${kind}&locale=es-CR`)))[0]!.id;
  await ok(send(api, "POST", "/auth/register", {
    givenNames: "Clienta", familyNames: run, email, password, whatsappPhone: "+50680000001",
    address: { countryCode: "CR", line: PRIVATE_LINE }, businessSlug: SLUG,
    legal: {
      termsDocumentId: await document("terms"), privacyDocumentId: await document("privacy"),
      acceptTerms: true, acknowledgePrivacy: true, processingConsent: true,
    },
    whatsappConsent: { granted: false },
  }));
  const token = new URL(await mailLink(email, "verify-email")).hash.slice("#token=".length);
  await ok(send(api, "POST", "/auth/verify-email", { token, password }));
  await ok(login(api, email, password));
  await ok(api.get(`/api/v1${me}/profile`));
  return { api, email, password, name: `Clienta ${run}` };
}

/** Books `clock` (Costa Rica time) of `day` through the API, for journeys that start from a booking. */
export async function book(customer: Customer, serviceIds: string[], professionalId: string, day: string, clock: string) {
  const offer = await availability(customer.api, serviceIds, professionalId, day);
  const slot = offer.slots.find((s) => s.startAt.startsWith(utc(day, clock)));
  if (!slot) throw new Error(`no free slot ${day} ${clock}`);
  return ok<{ id: string; version: number }>(send(customer.api, "POST", `${me}/appointments`,
    { serviceIds, professionalId, startAt: slot.startAt, quoteFingerprint: offer.quoteFingerprint },
    { "idempotency-key": `e2e-${tag("book")}` }));
}
