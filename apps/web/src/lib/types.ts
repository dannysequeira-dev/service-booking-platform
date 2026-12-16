/**
 * Auth, profile, legal and team DTOs come from contracts/openapi.json. Catalog, availability,
 * appointments and privacy requests are hand-written from contracts/api.md until the spec has them.
 */
import type { components } from "@booking/api-client";

type Schemas = components["schemas"];

export type Me = Schemas["Me"];
export type AuthConfig = Schemas["AuthConfig"];
export type Address = Schemas["Address"];
export type Profile = Schemas["ProfileResponse"];
export type ProfileUpdate = Schemas["ProfileUpdate"];
export type LegalDocument = Schemas["Document"];
export type LegalChoices = Schemas["LegalChoices"];
export type WhatsappChoice = Schemas["WhatsappChoice"];
export type RegisterRequest = Schemas["RegisterRequest"];
export type OnboardingRequest = Schemas["OnboardingRequest"];
export type AcceptRequest = Schemas["AcceptRequest"];
export type LegalKind = "terms" | "privacy" | "cookies" | "whatsapp_notice";

export interface Business {
  name: string;
  timezone: string;
  locale?: string;
  contactEmail?: string;
  contactPhone?: string;
  address?: string;
  policy?: { cancellationCutoffMinutes?: number; horizonDays?: number };
}

export interface Service {
  id: string;
  name: string;
  description?: string;
  defaultDurationMinutes?: number;
  priceMinor?: number;
  currency?: string;
}

export interface ServiceItem {
  serviceId: string;
  serviceName: string;
  durationMinutes: number;
  priceMinor?: number;
  currency?: string;
}

export interface Professional {
  id: string;
  displayName: string;
  bio?: string;
  specialties?: (string | { id?: string; name: string })[];
  photoUrl?: string | null;
  services?: ServiceItem[];
  totalServiceMinutes?: number;
}

export interface Slot {
  startAt: string;
  serviceEndAt: string;
  blockedUntilAt: string;
}

export interface Availability {
  quoteFingerprint: string;
  items: ServiceItem[];
  totalServiceMinutes: number;
  bufferMinutes: number;
  slots: Slot[];
  timezone: string;
}

export interface Appointment {
  id: string;
  version: number;
  status: string;
  items: ServiceItem[];
  professional: { id: string; displayName: string };
  startAt: string;
  serviceEndAt: string;
  blockedUntilAt: string;
  totalServiceMinutes: number;
  bufferMinutes: number;
  timezone: string;
  totalPriceMinor?: number;
  currency?: string;
  notifications?: { channel: string; status: string }[];
}

export interface PrivacyRequest {
  id: string;
  type: string;
  status: string;
}

export interface Page<T> {
  items: T[];
  nextCursor?: string | null;
}
