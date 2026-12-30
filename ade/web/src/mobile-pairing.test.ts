// Pairing (MOB-01): the code leaves the address at once, a pasted link for another computer is told apart, and the
// device's name and the connection's safety come from what the browser shows. Fake addresses only.
import { describe, expect, it } from "vitest";
import { computerOrigin, takePairingCode } from "./mobile-pairing";

describe("pairing", () => {
  it("keeps only another computer's origin for the shortcut", () => {
    const current = "https://first.test";
    expect(computerOrigin("https://second.test:443/mobile.html", current)).toBe("https://second.test");
    expect(computerOrigin("http://100.64.1.2:3434/", current)).toBe("http://100.64.1.2:3434");
    for (const invalid of [
      current,
      "file:///tmp",
      "https://user@second.test",
      "https://second.test/#token=abc",
      "https://second.test?token=abc",
      "https://second.test/session/1",
    ]) {
      expect(computerOrigin(invalid, current)).toBeNull();
    }
  });

  it("takes the code out of the address without a new history entry", () => {
    const replaced: string[] = [];
    const history = {
      state: { mobileDepth: 0 },
      replaceState: (_: unknown, __: string, url: string) => void replaced.push(url),
    };
    const code = takePairingCode(
      { href: "https://computer.test/mobile.html?x=1&token=secret-code#token=secret-code" },
      history,
    );
    expect(code).toBe("secret-code");
    expect(replaced).toEqual(["/mobile.html?x=1"]);
    expect(replaced.join("")).not.toContain("secret");
    expect(takePairingCode({ href: "https://computer.test/mobile.html#/" }, history)).toBeNull();
    expect(replaced).toHaveLength(1);
  });
});
