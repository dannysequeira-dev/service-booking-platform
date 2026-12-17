/** Costa Rica is UTC-6 all year. */
export function localDay(offsetDays: number): string {
  return new Date(Date.now() - 6 * 3_600_000 + offsetDays * 86_400_000).toISOString().slice(0, 10);
}

/** UTC instant (to the minute) of a Costa Rica wall-clock time. */
export function utc(day: string, clock: string): string {
  return new Date(`${day}T${clock}:00-06:00`).toISOString().slice(0, 16);
}
