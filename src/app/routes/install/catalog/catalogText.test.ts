import { describe, expect, it } from "vitest";
import { installsText } from "./catalogText";

describe("installsText", () => {
  it("shortens skills.sh install counts without rounding up", () => {
    expect(installsText(0)).toBe("0 installs");
    expect(installsText(1)).toBe("1 install");
    expect(installsText(999)).toBe("999 installs");
    expect(installsText(1_234)).toBe("1.2k installs");
    expect(installsText(999_950)).toBe("999k installs");
    expect(installsText(3_456_789)).toBe("3.4M installs");
  });
});
