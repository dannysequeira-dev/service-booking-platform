const LOCALE = "es-CR";

export function formatTime(instant: string, timeZone: string): string {
  return new Intl.DateTimeFormat(LOCALE, { timeZone, hour: "numeric", minute: "2-digit" }).format(new Date(instant));
}

export function formatDateTime(instant: string, timeZone: string): string {
  return new Intl.DateTimeFormat(LOCALE, {
    timeZone, weekday: "long", day: "numeric", month: "long", year: "numeric", hour: "numeric", minute: "2-digit",
  }).format(new Date(instant));
}

/** yyyy-mm-dd of an instant in the business timezone. */
export function localDate(instant: Date, timeZone: string): string {
  const parts = new Intl.DateTimeFormat("en-CA", { timeZone, year: "numeric", month: "2-digit", day: "2-digit" }).formatToParts(instant);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  return `${get("year")}-${get("month")}-${get("day")}`;
}

/** Calendar arithmetic on a local date (no 24h assumption about the timezone). */
export function addDays(date: string, days: number): string {
  const value = new Date(`${date}T00:00:00Z`);
  value.setUTCDate(value.getUTCDate() + days);
  return value.toISOString().slice(0, 10);
}

/** Time labels for a day's slots; repeated wall-clock times (DST) get their offset appended. */
export function slotLabels(starts: string[], timeZone: string): string[] {
  const labels = starts.map((s) => formatTime(s, timeZone));
  return labels.map((label, i) => {
    if (labels.indexOf(label) === labels.lastIndexOf(label)) return label;
    const offset = new Intl.DateTimeFormat(LOCALE, { timeZone, timeZoneName: "shortOffset" })
      .formatToParts(new Date(starts[i]!))
      .find((p) => p.type === "timeZoneName")?.value;
    return `${label} (${offset})`;
  });
}

export function formatMoney(minor: number, currency: string): string {
  const format = new Intl.NumberFormat(LOCALE, { style: "currency", currency });
  return format.format(minor / 10 ** (format.resolvedOptions().maximumFractionDigits ?? 2));
}

/** Sum only when every item is priced in one currency (contracts/data-model.md). */
export function totalPrice(items: { priceMinor?: number | null; currency?: string | null }[]): { priceMinor: number; currency: string } | null {
  const currency = items[0]?.currency;
  if (!currency || items.some((i) => typeof i.priceMinor !== "number" || i.currency !== currency)) return null;
  return { priceMinor: items.reduce((sum, i) => sum + (i.priceMinor ?? 0), 0), currency };
}
