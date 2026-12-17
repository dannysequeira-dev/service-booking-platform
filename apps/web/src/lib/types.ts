/** DTOs come from contracts/openapi.json through the generated client. */
import type { components } from "@booking/api-client";

type Schemas = components["schemas"];

export type Me = Schemas["Me"];
export type Membership = Schemas["MembershipInfo"];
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

export type Business = Schemas["PublicBusiness"];
export type Service = Schemas["PublicService"];
export type ServiceItem = Schemas["ServiceItem"];
export type Professional = Schemas["PublicProfessional"];
export type Slot = Schemas["Slot"];
export type Availability = Schemas["Availability"];
export type Appointment = Schemas["Appointment"];
export type AdminAppointment = Schemas["AdminAppointment"];
export type CancelReason = Schemas["CancelReason"];
export type CancelRequest = Schemas["CancelRequest"];
export type CreateAppointment = Schemas["CreateRequest"];
export type RescheduleRequest = Schemas["RescheduleRequest"];
export type OutcomeRequest = Schemas["OutcomeRequest"];

export type AdminService = Schemas["Service"];
export type ServiceRequest = Schemas["ServiceRequest"];
export type AdminProfessional = Schemas["Professional"];
export type ProfessionalRequest = Schemas["ProfessionalRequest"];
export type AssignmentRequest = Schemas["AssignmentRequest"];
export type Specialty = Schemas["Specialty"];
export type Schedule = Schemas["Schedule"];
export type Interval = Schemas["Interval"];
export type Closure = Schemas["Closure"];
export type Member = Schemas["Member"];
export type Invitation = Schemas["Invitation"];
export type Role = Schemas["Role"];
export type PermissionInfo = Schemas["PermissionInfo"];
export type RoleRequest = Schemas["RoleRequest"];
export type Settings = Schemas["Settings"];
export type SettingsRequest = Schemas["SettingsRequest"];
export type NotificationJob = Schemas["NotificationJob"];
export type VerifyEmailRequest = Schemas["VerifyEmailRequest"];

export interface Page<T> {
  items: T[];
  nextCursor?: string | null;
}

export type PrivacyRequest = Schemas["PrivacyRequest"];
export type NewPrivacyRequest = Schemas["NewPrivacyRequest"];
export type PrivacyReview = Schemas["PrivacyReview"];
export type AdminDocument = Schemas["AdminDocument"];
export type DocumentDraft = Schemas["DocumentDraft"];
export type AuditEvent = Schemas["AuditEvent"];
export type Dashboard = Schemas["Dashboard"];
export type LinkRequest = Schemas["LinkRequest"];
export type LinkResponse = Schemas["LinkResponse"];
export type WhatsappVerificationRequest = Schemas["WhatsappVerificationRequest"];
