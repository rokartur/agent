import { describe, expect, it } from "vitest";
import { AddressError, normalizeWebUrl, resolveAddress } from "./browser-address";

// The cases of T3 Code's resolveAddressBarInput (packages/shared/src/preview.test.ts), so both address bars agree.
describe("resolveAddress", () => {
  it("refuses schemes a web page cannot be, without repeating what was typed", () => {
    for (const [input, protocol] of [
      ["mailto:alice@example.com", "mailto:"],
      ["javascript:alert(1)", "javascript:"],
      ["data:text/html,<b>x</b>", "data:"],
      ["about:blank", "about:"],
      ["chrome://settings", "chrome:"],
      ["view-source:https://example.com", "view-source:"],
      ["file://server/share/page.html", "file:"],
    ] as const) {
      let error: unknown;
      try {
        resolveAddress(input);
      } catch (caught) {
        error = caught;
      }
      expect(error, input).toBeInstanceOf(AddressError);
      expect(error).toMatchObject({ reason: "unsupported-protocol", protocol });
      expect((error as Error).message).not.toContain(input);
    }
  });
});

describe("normalizeWebUrl", () => {
  it("refuses unparseable input without keeping credentials or tokens", () => {
    const raw = "https://user:password@example.com:bad/path?access_token=secret#fragment";
    let error: unknown;
    try {
      normalizeWebUrl(raw);
    } catch (caught) {
      error = caught;
    }
    expect(error).toBeInstanceOf(AddressError);
    expect(error).toMatchObject({ reason: "parse", protocol: "https:", inputLength: raw.length });
    expect((error as Error).message).not.toMatch(/user|password|access_token|secret|fragment/);
  });
});
