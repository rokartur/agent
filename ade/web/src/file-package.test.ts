import { expect, test } from "vitest";
import { makeDocument, epub, odf } from "../e2e/document-fixture";
import { readPackage } from "./file-package";
import { readDocument, resolvePart } from "./file-documents";

test("the archive reader validates one password supplied by its caller and never persists it", async () => {
  const text = "Only this document";
  const bytes = await makeDocument({ "entry.txt": text }, "Synthetic-test");
  expect(await readPackage(bytes, "entry.txt")).toEqual({ state: "locked", incorrect: false });
  expect(await readPackage(bytes, "entry.txt", "Incorrect-test")).toEqual({ state: "locked", incorrect: true });
  const result = await readPackage(bytes, "entry.txt", "Synthetic-test");
  expect(result.state).toBe("ready");
  if (result.state === "ready") expect(new TextDecoder().decode(result.files.get("entry.txt"))).toBe(text);
  expect(await readPackage(bytes, "entry.txt")).toEqual({ state: "locked", incorrect: false });
});

test("unsafe names, a missing part and an oversized entry are refused before extraction", async () => {
  for (const name of ["../entry.txt", "/entry.txt", "folder/../entry.txt"]) {
    expect((await readPackage(await makeDocument({ [name]: "sample" }), name)).state).toBe("error");
  }
  const bytes = await makeDocument({ "notes.txt": "sample" });
  expect((await readPackage(bytes, "missing.txt")).state).toBe("error");
  const huge = await makeDocument({ "notes.txt": new Uint8Array(16 * 1024 * 1024 + 1) });
  expect((await readPackage(huge, "notes.txt")).state).toBe("error");
});

function read(kind: string, entries: Record<string, string | Uint8Array>) {
  return readDocument(
    kind,
    new Map(
      Object.entries(entries).map(([name, value]) => [
        name,
        typeof value === "string" ? new TextEncoder().encode(value) : value,
      ]),
    ),
  );
}

test("package references stay in the document including relative links and escaped slashes", () => {
  expect(resolvePart("Book/ch/section.xhtml", "../photos/front%20cover.png#start")).toBe("Book/photos/front cover.png");
  expect(resolvePart("Book/page.xhtml", "/assets/audio.mp3")).toBe("assets/audio.mp3");
  for (const input of [
    "https://example.invalid/",
    "file:///tmp/x",
    "//remote",
    "../../outside",
    "%2e%2e/%2e%2e/x",
    "..\\..\\file",
  ])
    expect(resolvePart("Book/page.xhtml", input)).toBeNull();
});

test("document expansion, external declarations, missing book pages and DRM fail closed", () => {
  expect(() =>
    read("ods", { "content.xml": odf["content.xml"].replace('rows-repeated="2"', 'rows-repeated="10000001"') }),
  ).toThrow();
  expect(() =>
    read("docx", { "word/document.xml": "<!DOCTYPE document SYSTEM 'example.invalid'><document/>" }),
  ).toThrow();
  expect(() => read("epub", { ...epub, "META-INF/rights.xml": "<rights/>" })).toThrow(/DRM/);
  expect(() => read("epub", { ...epub, "META-INF/license.lcpl": "{}" })).toThrow(/DRM/);
  expect(() => read("epub", { "META-INF/container.xml": epub["META-INF/container.xml"] })).toThrow();
});
