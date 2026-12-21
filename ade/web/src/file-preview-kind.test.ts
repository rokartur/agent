import { expect, test } from "vitest";
import {
  delimiterOf,
  isRenderable,
  maskFrontmatter,
  previewKind,
  renderedModeOf,
  resolveLink,
} from "./file-preview-kind";

test("a path picks its viewer by extension like T3's FilePreviewPanel", () => {
  const cases: [string, ReturnType<typeof previewKind>][] = [
    ["README.md", "markdown"],
    ["docs/guide.MDX", "markdown"],
    ["notes.markdown", "markdown"],
    ["index.html", "html"],
    ["page.htm", "html"],
    ["paper.pdf", "pdf"],
    ["logo.png", "image"],
    ["icon.svg", "image"],
    ["photo.JPEG", "image"],
    ["clip.mp4", "video"],
    ["clip.webm", "video"],
    ["song.mp3", "audio"],
    ["voice.wav", "audio"],
    ["font.woff2", "font"],
    ["font.ttf", "font"],
    ["data.csv", "table"],
    ["data.tsv", "table"],
    ["analysis.ipynb", "notebook"],
    ["flow.mmd", "mermaid"],
    ["bundle.zip", "archive"],
    ["inventory.sqlite", "sqlite"],
    ["orders.SQLITE3", "sqlite"],
    ["notes.db", "sqlite"],
    ["Disk Image.DMG", "archive"],
    ["report.docx", "archive"],
    ["book.epub", "archive"],
    ["src/main.rs", "text"],
    ["Makefile", "text"],
  ];
  for (const [path, kind] of cases) expect(previewKind(path), path).toBe(kind);
});

test("tables split on their own delimiter", () => {
  expect(delimiterOf("a.csv")).toBe(",");
  expect(delimiterOf("a.TSV")).toBe("\t");
  expect(delimiterOf("a.txt")).toBeNull();
});

test("Markdown, HTML, Mermaid and tables have a rendered and a source view", () => {
  expect(renderedModeOf("a.md")).toBe("markdown");
  expect(renderedModeOf("a.html")).toBe("html");
  expect(renderedModeOf("a.csv")).toBe("table");
  expect(renderedModeOf("a.mmd")).toBe("mermaid");
  expect(renderedModeOf("a.Mermaid")).toBe("mermaid");
  expect(renderedModeOf("a.rs")).toBeNull();
  expect(renderedModeOf("a.pdf")).toBeNull();
  // Rendered Markdown holds the whole file: past 64 MiB it stays in the plain viewer (FULL_TEXT_MAX_BYTES).
  expect(isRenderable("a.md", 1024)).toBe(true);
  expect(isRenderable("a.md", 65 * 1024 * 1024)).toBe(false);
});

test("a link in a Markdown file resolves from the file's folder and never leaves the project", () => {
  expect(resolveLink("docs/guide.md", "img/a.png")).toEqual({ path: "docs/img/a.png", line: undefined });
  expect(resolveLink("docs/guide.md", "../README.md#L12")).toEqual({ path: "README.md", line: 12 });
  expect(resolveLink("docs/guide.md", "./b.md:7")).toEqual({ path: "docs/b.md", line: 7 });
  expect(resolveLink("docs/guide.md", "/src/main.rs")).toEqual({ path: "src/main.rs", line: undefined });
  expect(resolveLink("docs/guide.md", "../../etc/passwd")).toBeNull();
  expect(resolveLink("docs/guide.md", "https://example.com/x.png")).toBeNull();
  expect(resolveLink("docs/guide.md", "#heading")).toBeNull();
  expect(resolveLink("a.md", "my%20file.md")).toEqual({ path: "my file.md", line: undefined });
});

test("source links keep the start column, a fragment takes priority over a literal colon suffix", () => {
  const link = (target: string) => resolveLink("docs/guide.md", target);
  expect(link("../src/main.ts:7:5")).toEqual({ path: "src/main.ts", line: 7, column: 5 });
  expect(link("../src/main.ts#L7C5-L9C2")).toEqual({ path: "src/main.ts", line: 7, column: 5 });
  expect(link("./file.txt:12#L5C3")).toEqual({ path: "docs/file.txt:12", line: 5, column: 3 });
  expect(link("./a%3A4.txt#L8-L9")).toEqual({ path: "docs/a:4.txt", line: 8 });
  expect(link("../../outside#L5C1")).toBeNull();
  expect(link("https://example.com/file.ts:7:5")).toBeNull();
});

test("YAML front matter shows as a code block rather than a rule and a heading", () => {
  expect(maskFrontmatter("---\ntitle: x\n---\n# Body")).toBe("```yaml\ntitle: x\n```\n# Body");
  expect(maskFrontmatter("# No front matter\n---\n")).toBe("# No front matter\n---\n");
});
