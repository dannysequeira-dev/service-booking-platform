/** Server-only reads of public data through the internal API address. Runtime configuration. */
import { asList } from "./api";
import type { Business, LegalDocument, LegalKind, Professional, Service } from "./types";

export function businessSlug(): string {
  return process.env.BUSINESS_SLUG || "demo-salon";
}

async function read<T>(path: string): Promise<T> {
  const base = process.env.INTERNAL_API_URL || "http://127.0.0.1:8081";
  const response = await fetch(`${base}/api/v1/b/${encodeURIComponent(businessSlug())}${path}`, {
    cache: "no-store",
    signal: AbortSignal.timeout(4000),
  });
  if (!response.ok) throw new Error(`public read failed: ${response.status}`);
  return (await response.json()) as T;
}

export async function getBusiness(): Promise<Business | null> {
  return read<Business>("/public/business").catch(() => null);
}

export async function getServices(): Promise<Service[] | null> {
  return read<unknown>("/public/services").then((d) => asList<Service>(d), () => null);
}

/** The contract lists professionals per service selection, so merge one query per service. */
export async function getPublishedProfessionals(services: Service[]): Promise<Professional[] | null> {
  try {
    const lists = await Promise.all(
      services.slice(0, 10).map((s) => read<unknown>(`/public/professionals?serviceIds=${encodeURIComponent(s.id)}`)),
    );
    const byId = new Map(lists.flatMap((d) => asList<Professional>(d)).map((p) => [p.id, p]));
    return [...byId.values()];
  } catch {
    return null;
  }
}

export async function getLegalDocument(kind: LegalKind): Promise<LegalDocument | null> {
  const data = await read<unknown>(`/legal/documents?kind=${kind}&locale=es-CR`);
  return asList<LegalDocument>(data)[0] ?? null;
}
