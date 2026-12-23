import { describe, expect, it } from "vitest";
import {
  AddressError,
  isValidSearchTemplate,
  normalizeWebUrl,
  resolveAddress,
  searchTemplate,
  shownAddress,
} from "./browser-address";

const web = (url: string) => ({ kind: "web", url });
const search = (text: string) => web(`https://duckduckgo.com/?q=${encodeURIComponent(text)}`);

// The cases of T3 Code's resolveAddressBarInput (packages/shared/src/preview.test.ts), so both address bars agree.
describe("resolveAddress", () => {
  it("opens the outer address when it contains another URL", () => {
    expect(resolveAddress("localhost:3000/?next=https://example.com")).toEqual(
      web("http://localhost:3000/?next=https://example.com"),
    );
  });

  it("opens what users type as addresses", () => {
    expect(resolveAddress("//127.0.0.1:44605/health")).toEqual(web("http://127.0.0.1:44605/health"));
    expect(resolveAddress("//example.com/docs")).toEqual(web("https://example.com/docs"));
    expect(resolveAddress("localhost:5173")).toEqual(web("http://localhost:5173/"));
    expect(resolveAddress("127.0.0.1:3000/path")).toEqual(web("http://127.0.0.1:3000/path"));
    expect(resolveAddress("my-box.tailnet.ts.net")).toEqual(web("https://my-box.tailnet.ts.net/"));
    expect(resolveAddress("cnn.com")).toEqual(web("https://cnn.com/"));
    expect(resolveAddress("devbox:8080")).toEqual(web("https://devbox:8080/"));
    expect(resolveAddress(" https://example.com/a b ")).toEqual(web("https://example.com/a%20b"));
    expect(resolveAddress("localhost:3000?q=a b")).toEqual(web("http://localhost:3000/?q=a%20b"));
    expect(resolveAddress("127.0.0.1:3000#a b")).toEqual(web("http://127.0.0.1:3000/#a%20b"));
    expect(resolveAddress("example.com:8080")).toEqual(web("https://example.com:8080/"));
    expect(resolveAddress("[::1]:3000")).toEqual(web("http://[::1]:3000/"));
    expect(resolveAddress("app.localhost:5173")).toEqual(web("http://app.localhost:5173/"));
    expect(resolveAddress("app.localhost:5173/hello world")).toEqual(web("http://app.localhost:5173/hello%20world"));
    expect(resolveAddress("api.dev.localhost:3000#my section")).toEqual(
      web("http://api.dev.localhost:3000/#my%20section"),
    );
    expect(resolveAddress("app.localhost/hello world")).toEqual(web("http://app.localhost/hello%20world"));
    expect(resolveAddress("localhost?q=a b")).toEqual(web("http://localhost/?q=a%20b"));
    expect(resolveAddress("localhost./health")).toEqual(web("http://localhost./health"));
    expect(resolveAddress("localhost.?debug=1")).toEqual(web("http://localhost./?debug=1"));
    expect(resolveAddress("192.168.1.5:3000")).toEqual(web("https://192.168.1.5:3000/"));
  });

  it.each([
    "localhost:3000 is not responding",
    "-a.localhost:3000/hello world",
    "10.0.0.0/8 vs 172.16.0.0/12",
    "16:9/4:3 ratio",
  ])("searches for text with spaces that only resembles an address: %s", (input) => {
    expect(resolveAddress(input)).toEqual(search(input));
  });

  it("searches for text that is not an address", () => {
    expect(resolveAddress("weather")).toEqual(web("https://duckduckgo.com/?q=weather"));
    expect(resolveAddress("//eslint-disable-next-line")).toEqual(search("//eslint-disable-next-line"));
    expect(resolveAddress("how to center a div")).toEqual(search("how to center a div"));
    expect(resolveAddress("what is cnn.com")).toEqual(search("what is cnn.com"));
    expect(resolveAddress("what is https://example.com")).toEqual(search("what is https://example.com"));
    expect(resolveAddress("what is 10:30")).toEqual(search("what is 10:30"));
    expect(resolveAddress("std::vector")).toEqual(web("https://duckduckgo.com/?q=std%3A%3Avector"));
    expect(resolveAddress("re:invent")).toEqual(search("re:invent"));
    expect(resolveAddress("note: buy milk")).toEqual(search("note: buy milk"));
  });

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

  it("opens a file on this computer by its path or file URL", () => {
    expect(resolveAddress("/Users/me/site/index.html")).toEqual({ kind: "file", path: "/Users/me/site/index.html" });
    expect(resolveAddress(" /Users/me/My Site/a b.html ")).toEqual({
      kind: "file",
      path: "/Users/me/My Site/a b.html",
    });
    expect(resolveAddress("~/site/index.html")).toEqual({ kind: "file", path: "~/site/index.html" });
    expect(resolveAddress("file:///Users/me/My%20Site/z%C5%82o%C5%BC.html")).toEqual({
      kind: "file",
      path: "/Users/me/My Site/złoż.html",
    });
    expect(resolveAddress("file://localhost/tmp/a.html")).toEqual({ kind: "file", path: "/tmp/a.html" });
  });

  it("opens a file of a Windows drive by its path or file URL", () => {
    const file = (path: string) => ({ kind: "file", path });
    expect(resolveAddress("C:\\Users\\me\\My Site\\a.html")).toEqual(file("C:\\Users\\me\\My Site\\a.html"));
    expect(resolveAddress("d:/site/a.html")).toEqual(file("d:/site/a.html"));
    expect(resolveAddress("~\\site\\a.html")).toEqual(file("~\\site\\a.html"));
    expect(resolveAddress("file:///C:/Users/me/My%20Site/a.html")).toEqual(file("C:/Users/me/My Site/a.html"));
    expect(resolveAddress("c:8080")).toEqual(web("https://c:8080/"));
  });

  it("searches with the chosen engine and still opens addresses directly", () => {
    const google = searchTemplate("google", "");
    expect(resolveAddress("how to center a div", google)).toEqual(
      web("https://www.google.com/search?q=how%20to%20center%20a%20div"),
    );
    expect(resolveAddress("cnn.com", google)).toEqual(web("https://cnn.com/"));
    expect(resolveAddress("a&b", "https://search.example/?q=%s&lang=en")).toEqual(
      web("https://search.example/?q=a%26b&lang=en"),
    );
  });

  it("refuses an empty address", () => {
    expect(() => resolveAddress("   ")).toThrow(expect.objectContaining({ reason: "empty" }));
  });
});

describe("searchTemplate", () => {
  it("uses a valid custom template and falls back to DuckDuckGo for an unusable one", () => {
    expect(searchTemplate("custom", " https://search.example/?q=%s ")).toBe("https://search.example/?q=%s");
    for (const custom of [
      "https://search.example/?q=",
      "javascript:alert('%s')",
      "https://%s.example.com/",
      "https://%s@search.example/?q=%s",
    ]) {
      expect(isValidSearchTemplate(custom), custom).toBe(false);
      expect(searchTemplate("custom", custom)).toBe("https://duckduckgo.com/?q=%s");
    }
    expect(searchTemplate("kagi", "")).toBe("https://kagi.com/search?q=%s");
  });
});

describe("normalizeWebUrl", () => {
  it.each([
    ["127.0.0.2:3000/path", "http://127.0.0.2:3000/path"],
    ["127.0.0.2.example.com:3000", "https://127.0.0.2.example.com:3000/"],
    ["app.localhost:5173", "http://app.localhost:5173/"],
    ["0.0.0.0?debug=1", "http://0.0.0.0/?debug=1"],
  ])("infers the scheme for %s", (input, expected) => {
    expect(normalizeWebUrl(input)).toBe(expected);
  });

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

describe("shownAddress", () => {
  it("shows a local page by its file URL and a web page as it is", () => {
    expect(shownAddress({ kind: "file", path: "/Users/me/My Site/a.html" })).toBe("file:///Users/me/My%20Site/a.html");
    for (const path of ["C:\\Users\\me\\My Site\\a.html", "C:/Users/me/My Site/a.html"])
      expect(shownAddress({ kind: "file", path })).toBe("file:///C:/Users/me/My%20Site/a.html");
    expect(shownAddress({ kind: "web", url: "https://example.com/" })).toBe("https://example.com/");
  });
});
