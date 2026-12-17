import type { components } from "@booking/api-client";

type Schemas = components["schemas"];

export type Client = Schemas["ClientSummary"];
/** `address` is only present with clients.read.all. */
export type ClientDetail = Schemas["ClientDetail"];
export type ClientNote = Schemas["ClientNote"];
export type ClientInput = Schemas["ClientInput"];
export type StaffWhatsappRequest = Schemas["StaffWhatsappRequest"];

/** Empty optional fields clear on update; an address needs at least its line. */
export function clientInput(values: Record<string, string>): ClientInput {
  const text = (key: string) => (values[key] ?? "").trim();
  return {
    givenNames: text("givenNames"),
    familyNames: text("familyNames"),
    ...(values.email === undefined ? {} : { email: text("email") }),
    whatsappPhone: text("whatsappPhone"),
    ...(text("line")
      ? {
          address: {
            countryCode: text("countryCode") || "CR",
            line: text("line"),
            province: text("province") || null,
            locality: text("locality") || null,
            district: text("district") || null,
          },
        }
      : {}),
  };
}
