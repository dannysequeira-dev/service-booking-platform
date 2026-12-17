import { describe, expect, it } from "vitest";
import { addDays, localDate, slotLabels, totalPrice } from "./format";

describe("dates", () => {
  it("uses the business timezone for the local date", () => {
    expect(localDate(new Date("2026-12-18T03:00:00Z"), "America/Costa_Rica")).toBe("2026-12-17");
  });

  it("does calendar arithmetic across month and year ends", () => {
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(addDays("2027-03-01", -1)).toBe("2027-02-28");
  });

  it("disambiguates repeated wall-clock times", () => {
    // 01:30 happens twice in New York on 2026-11-01.
    const labels = slotLabels(["2026-11-01T05:30:00Z", "2026-11-01T06:30:00Z"], "America/New_York");
    expect(labels[0]).not.toBe(labels[1]);
  });

  it("leaves unambiguous labels without offset", () => {
    expect(slotLabels(["2026-12-18T15:00:00Z"], "America/Costa_Rica")[0]).not.toContain("GMT");
  });
});

describe("totalPrice", () => {
  it("sums only fully and consistently priced bundles", () => {
    expect(totalPrice([{ priceMinor: 100, currency: "CRC" }, { priceMinor: 50, currency: "CRC" }])).toEqual({ priceMinor: 150, currency: "CRC" });
    expect(totalPrice([{ priceMinor: 100, currency: "CRC" }, {}])).toBeNull();
    expect(totalPrice([{ priceMinor: 100, currency: "CRC" }, { priceMinor: 1, currency: "USD" }])).toBeNull();
    expect(totalPrice([])).toBeNull();
  });
});
