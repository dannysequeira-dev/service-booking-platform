import { describe, expect, it } from "vitest";
import { ADMIN_NAV, fromMinor, gridRange, hasAny, minutesOfDay, startOfDay, toMinor, weekOf } from "./admin";

describe("admin helpers", () => {
  it("hides navigation without permission and shows everything to the owner", () => {
    const visible = (permissions: string[], owner = false) => ADMIN_NAV.filter((i) => hasAny({ permissions, owner }, ...i.any)).map((i) => i.key);
    expect(visible(["appointments.read.own", "schedule.read.own"])).toEqual(["dashboard", "agenda", "schedules"]);
    expect(visible([])).toEqual([]);
    expect(visible([], true)).toHaveLength(ADMIN_NAV.length);
  });

  it("resolves local days in the business timezone, including daylight saving", () => {
    expect(startOfDay("2026-12-18", "America/Costa_Rica")).toBe("2026-12-18T06:00:00.000Z");
    expect(startOfDay("2026-03-09", "America/New_York")).toBe("2026-03-09T04:00:00.000Z");
    expect(minutesOfDay("2026-12-18T15:30:00Z", "2026-12-18", "America/Costa_Rica")).toBe(570);
  });

  it("builds Monday based weeks and a grid that fits the protected buffer", () => {
    expect(weekOf("2026-12-20")[0]).toBe("2026-12-14");
    expect(weekOf("2026-12-14")[6]).toBe("2026-12-20");
    expect(gridRange([{ from: 420, to: 1150 }])).toEqual({ from: 420, to: 1200 });
    expect(gridRange([])).toEqual({ from: 480, to: 1080 });
  });

  it("converts prices between major and minor units", () => {
    expect(toMinor("12500,50", "CRC")).toBe(1250050);
    expect(toMinor(" ", "CRC")).toBeNull();
    expect(fromMinor(1250050, "CRC")).toBe("12500.5");
  });
});
