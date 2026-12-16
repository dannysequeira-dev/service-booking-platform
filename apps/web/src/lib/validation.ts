export type FieldErrors = Record<string, string>;

export const PASSWORD_MIN = 10;

/** Client-side convenience only; the server is the authority. */
export function validateForm(values: Record<string, string>, required: string[], newPasswordFields: string[] = []): FieldErrors {
  const errors: FieldErrors = Object.fromEntries(required.filter((n) => !values[n]?.trim()).map((n) => [n, "required"]));
  if (values.email && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(values.email.trim())) errors.email = "invalid_email";
  if (values.whatsappPhone && !/^\+[1-9]\d{6,14}$/.test(normalizePhone(values.whatsappPhone))) errors.whatsappPhone = "invalid_phone";
  // Length rules apply only when choosing a password, never at login.
  for (const name of newPasswordFields) {
    if (values[name] && values[name].length < PASSWORD_MIN) errors[name] = "too_short";
  }
  return errors;
}

export function normalizePhone(phone: string): string {
  return phone.replace(/[\s()-]/g, "");
}

export function addressFrom(values: Record<string, string>) {
  const text = (name: string) => values[name]?.trim() || undefined;
  return {
    countryCode: values.countryCode ?? "",
    line: values.line?.trim() ?? "",
    province: text("province"),
    locality: text("locality"),
    district: text("district"),
  };
}

/** Only same-origin relative paths are accepted as a post-login destination. */
export function safeNext(next: string | null | undefined, fallback = "/cuenta/citas"): string {
  if (!next || !next.startsWith("/") || next.startsWith("//") || /[\\\u0000-\u001f]/.test(next)) return fallback;
  return next;
}
