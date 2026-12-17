import { describe, expect, it } from "vitest";
import { clientInput } from "./clients";

describe("client input", () => {
  it("omits the address without a line and the email of linked accounts", () => {
    expect(clientInput({ givenNames: " Ana ", familyNames: "", whatsappPhone: "", line: "  " })).toEqual({
      givenNames: "Ana", familyNames: "", whatsappPhone: "",
    });
  });

  it("builds the address when a line is present", () => {
    expect(clientInput({ givenNames: "Ana", email: "ana@example.test", line: "Calle 1" }).address).toMatchObject({ countryCode: "CR", line: "Calle 1", province: null });
  });
});
