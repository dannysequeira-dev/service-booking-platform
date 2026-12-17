import type { Interval } from "./types";

const TIME = /^([01]\d|2[0-3]):[0-5]\d$|^24:00$/;

/** Intervals use local `HH:MM` (`24:00` = end of day), must be ordered and not overlap. */
export function validIntervals(intervals: Interval[]): boolean {
  const sorted = [...intervals].sort((a, b) => a.from.localeCompare(b.from));
  return sorted.every((x, i) => TIME.test(x.from) && TIME.test(x.to) && x.from < x.to && (i === 0 || sorted[i - 1]!.to <= x.from));
}
