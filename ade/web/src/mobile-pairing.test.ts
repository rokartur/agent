// Pairing (MOB-01): the code leaves the address at once, a pasted link for another computer is told apart, and the
// device's name and the connection's safety come from what the browser shows. Fake addresses only.
import { describe, expect, it } from "vitest";
import {
  certificateSteps,
  codeOf,
  computerOrigin,
  deviceLabel,
  httpsOriginFor,
  parsePairingInput,
  platformOf,
  probeHttps,
  securityOf,
  takePairingCode,
  untrustedCertificate,
} from "./mobile-pairing";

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

  it("reads the code from T3's #token= or ?token=", () => {
    expect(codeOf(new URL("https://computer.test/mobile.html#token=abc123"))).toBe("abc123");
    expect(codeOf(new URL("https://computer.test/mobile.html?token=xyz789"))).toBe("xyz789");
    expect(codeOf(new URL("https://computer.test/mobile.html#/session/1"))).toBeNull();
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

  it("tells a code, a link for this computer and a link for another one apart", () => {
    const here = "https://computer.test";
    expect(parsePairingInput("  ABC-123_def ", here)).toEqual({ kind: "code", code: "ABC-123_def" });
    expect(parsePairingInput("https://computer.test/mobile.html#token=abcdef", here)).toEqual({
      kind: "code",
      code: "abcdef",
    });
    expect(parsePairingInput("https://other.test:8443/mobile.html#token=abcdef", here)).toEqual({
      kind: "elsewhere",
      origin: "https://other.test:8443",
      code: "abcdef",
    });
    expect(parsePairingInput("", here).kind).toBe("invalid");
    expect(parsePairingInput("https://computer.test/mobile.html", here).kind).toBe("invalid");
    expect(parsePairingInput("not a code!", here).kind).toBe("invalid");
  });

  it("names the device by its kind and browser only", () => {
    const iphone =
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
    const pixel =
      "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.0.0 Mobile Safari/537.36";
    expect(deviceLabel(iphone, true)).toBe("iPhone · Safari");
    expect(deviceLabel(pixel, true)).toMatch(/^Android/);
    expect(deviceLabel(pixel, true)).toContain("Chrome");
    expect(platformOf(iphone, true)).toBe("ios");
    expect(platformOf(pixel, true)).toBe("android");
    expect(certificateSteps("android").join(" ")).toContain("CA certificate");
    expect(certificateSteps("ios").join(" ")).toContain("Certificate trust settings");
  });

  it("says how safe the address is", () => {
    expect(securityOf({ protocol: "https:", hostname: "computer.test" })).toBe("https");
    expect(securityOf({ protocol: "http:", hostname: "localhost" })).toBe("loopback");
    expect(securityOf({ protocol: "http:", hostname: "127.0.0.1" })).toBe("loopback");
    expect(securityOf({ protocol: "http:", hostname: "100.101.102.103" })).toBe("tailnet");
    expect(securityOf({ protocol: "http:", hostname: "computer.tail1234.ts.net" })).toBe("tailnet");
    expect(securityOf({ protocol: "http:", hostname: "192.168.1.20" })).toBe("lan");
    expect(securityOf({ protocol: "http:", hostname: "100.200.1.1" })).toBe("public");
    expect(securityOf({ protocol: "http:", hostname: "example.org" })).toBe("public");
  });

  it("probes HTTPS without credentials and reads an untrusted certificate from the service worker", async () => {
    const seen: [string, RequestInit | undefined][] = [];
    const ok = (async (url: string, init?: RequestInit) => {
      seen.push([url, init]);
      return new Response(null, { status: 204 });
    }) as unknown as typeof fetch;
    expect(await probeHttps("https://computer.test", ok)).toBe("trusted");
    expect(seen[0]?.[0]).toBe("https://computer.test/client/v1/ping");
    expect(seen[0]?.[1]).toMatchObject({ mode: "no-cors", credentials: "omit" });
    const failing = (async () => {
      throw new TypeError("Failed to fetch");
    }) as unknown as typeof fetch;
    expect(await probeHttps("https://computer.test", failing)).toBe("unreachable");
    expect(httpsOriginFor({ hostname: "fd00::1" }, "8443")).toBe("https://[fd00::1]:8443");
    const security = Object.assign(new Error("bad certificate"), { name: "SecurityError" });
    expect(untrustedCertificate(security, "https:")).toBe(true);
    expect(untrustedCertificate(security, "http:")).toBe(false);
  });
});
