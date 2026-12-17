import { describe, expect, it } from "vitest";
import { validIntervals } from "./schedule";

describe("schedule intervals", () => {
  it("accepts a day split by lunch and the end of day", () => {
    expect(validIntervals([{ from: "13:00", to: "24:00" }, { from: "08:00", to: "12:00" }])).toBe(true);
    expect(validIntervals([])).toBe(true);
  });

  it("rejects reversed, overlapping or malformed intervals", () => {
    expect(validIntervals([{ from: "12:00", to: "08:00" }])).toBe(false);
    expect(validIntervals([{ from: "08:00", to: "12:00" }, { from: "11:00", to: "13:00" }])).toBe(false);
    expect(validIntervals([{ from: "8:00", to: "12:00" }])).toBe(false);
  });
});
