import { api } from "./api";
import { addDays, localDate } from "./format";
import type { Membership, Page } from "./types";

/** UI convenience only: the API enforces every permission and scope. */
export function hasAny(membership: Pick<Membership, "permissions" | "owner">, ...keys: string[]): boolean {
  return membership.owner || keys.some((k) => membership.permissions.includes(k));
}

export const ADMIN_NAV = [
  { href: "/admin", key: "dashboard", any: ["appointments.read.all", "appointments.read.own", "clients.read.all", "notifications.read"] },
  { href: "/admin/agenda", key: "agenda", any: ["appointments.read.all", "appointments.read.own"] },
  { href: "/admin/clientes", key: "clients", any: ["clients.read.all", "clients.read.assigned"] },
  { href: "/admin/servicios", key: "services", any: ["catalog.read"] },
  { href: "/admin/profesionales", key: "professionals", any: ["catalog.read"] },
  { href: "/admin/horarios", key: "schedules", any: ["schedule.read.all", "schedule.read.own"] },
  { href: "/admin/equipo", key: "team", any: ["team.read", "team.manage"] },
  { href: "/admin/roles", key: "roles", any: ["roles.manage"] },
  { href: "/admin/notificaciones", key: "notifications", any: ["notifications.read"] },
  { href: "/admin/configuracion", key: "settings", any: ["settings.read"] },
  { href: "/admin/legal", key: "legal", any: ["legal.publish"] },
  { href: "/admin/privacidad", key: "privacy", any: ["privacy.manage"] },
  { href: "/admin/auditoria", key: "audit", any: ["audit.read"] },
] as const;

/** Follows cursors for short reference lists (dropdowns, a week of agenda). Bounded at 1000 rows. */
export async function fetchAll<T>(path: string, query: Record<string, string | number | undefined> = {}): Promise<T[]> {
  const items: T[] = [];
  let cursor: string | undefined;
  for (let page = 0; page < 10; page += 1) {
    const data = await api.get<Page<T>>(path, { query: { ...query, limit: 100, cursor } });
    items.push(...data.items);
    if (!data.nextCursor) break;
    cursor = data.nextCursor;
  }
  return items;
}

function wallClock(instant: number, timeZone: string): number {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone, hourCycle: "h23", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit",
  }).formatToParts(new Date(instant));
  const get = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  return Date.UTC(get("year"), get("month") - 1, get("day"), get("hour"), get("minute"));
}

/** UTC instant of local midnight in the business timezone. */
export function startOfDay(date: string, timeZone: string): string {
  const target = Date.parse(`${date}T00:00:00Z`);
  let guess = target;
  // Two passes settle the offset across a daylight saving change.
  for (let i = 0; i < 2; i += 1) guess += target - wallClock(guess, timeZone);
  return new Date(guess).toISOString();
}

/** Minutes after local midnight of `date`; negative or above 1440 for other days. */
export function minutesOfDay(instant: string, date: string, timeZone: string): number {
  return Math.round((wallClock(Date.parse(instant), timeZone) - Date.parse(`${date}T00:00:00Z`)) / 60000);
}

/** Monday to Sunday containing `date`. */
export function weekOf(date: string): string[] {
  const weekday = new Date(`${date}T00:00:00Z`).getUTCDay();
  const monday = addDays(date, -((weekday + 6) % 7));
  return Array.from({ length: 7 }, (_, i) => addDays(monday, i));
}

export function today(timeZone: string): string {
  return localDate(new Date(), timeZone);
}

/** Hour-aligned window of the grid: at least 08:00-18:00, widened to fit every block. */
export function gridRange(blocks: { from: number; to: number }[]): { from: number; to: number } {
  const from = Math.min(480, ...blocks.map((b) => b.from));
  const to = Math.max(1080, ...blocks.map((b) => b.to));
  return { from: Math.max(0, Math.floor(from / 60) * 60), to: Math.min(1440, Math.ceil(to / 60) * 60) };
}

const digits = (currency: string) => new Intl.NumberFormat("es-CR", { style: "currency", currency }).resolvedOptions().maximumFractionDigits ?? 2;

/** Price inputs use major units; the API uses minor units. Empty means no price. */
export function toMinor(value: string, currency: string): number | null {
  const amount = Number(value.trim().replace(",", "."));
  return value.trim() === "" || !Number.isFinite(amount) ? null : Math.round(amount * 10 ** digits(currency));
}

export function fromMinor(minor: number | null | undefined, currency: string): string {
  return typeof minor === "number" ? String(minor / 10 ** digits(currency)) : "";
}
