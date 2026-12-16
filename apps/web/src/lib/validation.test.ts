import { describe, expect, it } from "vitest";
import { addressFrom, normalizePhone, safeNext, validateForm } from "./validation";

describe("validation", () => {
  it("flags required, email and phone problems", () => {
    expect(validateForm({ email: "nope", whatsappPhone: "8888", line: " " }, ["line"])).toEqual({
      line: "required",
      email: "invalid_email",
      whatsappPhone: "invalid_phone",
    });
  });

  it("accepts a formatted E.164 phone", () => {
    expect(validateForm({ whatsappPhone: "+506 8888-7777" }, [])).toEqual({});
    expect(normalizePhone("+506 8888-7777")).toBe("+50688887777");
  });

  it("applies password length only when choosing a password", () => {
    expect(validateForm({ password: "short" }, ["password"])).toEqual({});
    expect(validateForm({ password: "short" }, ["password"], ["password"])).toEqual({ password: "too_short" });
  });

  it("omits empty optional address parts", () => {
    expect(JSON.parse(JSON.stringify(addressFrom({ countryCode: "CR", line: " Calle 1 ", province: "" })))).toEqual({ countryCode: "CR", line: "Calle 1" });
  });

  it("only allows same-origin relative return paths", () => {
    expect(safeNext("/reservar")).toBe("/reservar");
    for (const bad of ["//evil.test", "https://evil.test", "/\\evil.test", "/a\nb", undefined]) {
      expect(safeNext(bad)).toBe("/cuenta/citas");
    }
  });
});
