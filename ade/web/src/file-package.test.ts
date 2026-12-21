import { expect, test } from "vitest";
import { makeDocument, letter, workbook, epub, odf, slides } from "../e2e/document-fixture";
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

test("word paragraphs, slide order and EPUB spine are preserved, scripts and external images are omitted", () => {
  const doc = read("docx", letter);
  expect(doc.type).toBe("pages");
  expect(JSON.stringify(doc)).toContain("Agenda");
  expect(JSON.stringify(doc)).toContain("Bring ");
  const deck = read("pptx", slides);
  expect(deck.type).toBe("pages");
  if (deck.type === "pages") {
    expect(deck.pages).toHaveLength(2);
    expect(JSON.stringify(deck.pages[0])).toContain("First steps");
    expect(JSON.stringify(deck.pages[1])).toContain("Summary");
  }
  const book = read("epub", epub);
  expect(book.type).toBe("pages");
  if (book.type === "pages") {
    expect(book.pages).toHaveLength(2);
    expect(JSON.stringify(book.pages[0])).toContain("Chapter one");
    expect(JSON.stringify(book.pages[0])).toContain("Book/media/dot.png");
    expect(JSON.stringify(book)).not.toContain("Do not display");
    expect(JSON.stringify(book)).not.toContain("example.invalid");
  }
});

test("workbooks respect relationships, shared strings, cached values, sparse columns and repeated ODF rows", () => {
  const data = read("xlsx", workbook(4000));
  expect(data.type).toBe("sheets");
  if (data.type === "sheets") {
    expect(data.sheets.map((sheet) => sheet.name)).toEqual(["Items", "Totals"]);
    expect(data.sheets[0]?.rows[0]).toEqual(["Number", "", "Row label"]);
    expect(data.sheets[0]?.rows[4000]).toEqual(["4000", "", "Row 4000"]);
    expect(data.sheets[1]?.rows[0]).toEqual(["3", "TRUE"]);
  }
  const sheet = read("ods", odf);
  expect(sheet.type).toBe("sheets");
  if (sheet.type === "sheets")
    expect(sheet.sheets[0]?.rows).toEqual([
      ["Result", "Result", "42"],
      ["Result", "Result", "42"],
    ]);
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
