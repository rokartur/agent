import { join } from "node:path";
import { expect, test } from "vitest";
import { noticeManifest, webPage } from "../npm-licenses";
import { searchNotices } from "./settings-licenses-model";

const { packages, versions } = noticeManifest(join(import.meta.dirname, ".."));

test("every package the interface is built from is listed with its version and license", () => {
  const react = packages.find(({ name }) => name === "react")!;
  expect(react.version).toMatch(/^\d+\.\d+\.\d+/);
  expect(react.license).toBe("MIT");
  expect(react.source).toBe("https://github.com/react/react");
  expect(react.text).toContain("Permission is hereby granted");
  // Needed by react-dom alone.
  expect(packages.map(({ name }) => name)).toContain("scheduler");
  expect(packages.filter(({ version, license }) => !version || !license)).toEqual([]);
});

test("the tools' versions come from the script that downloads them", () => {
  expect(Object.keys(versions).toSorted()).toEqual(["fd", "jq", "lucide-static", "ripgrep", "transcribe.cpp"]);
});

test("a repository becomes the address of its page", () => {
  expect(webPage({ url: "git+https://github.com/a/b.git" })).toBe("https://github.com/a/b");
  expect(webPage({ url: "git://github.com/a/b.git" })).toBe("https://github.com/a/b");
  expect(webPage("github:a/b.js")).toBe("https://github.com/a/b.js");
  expect(webPage("a/b")).toBe("https://github.com/a/b");
  expect(webPage("javascript:alert(1)")).toBeUndefined();
  expect(webPage(undefined)).toBeUndefined();
});

test("the search finds a notice by its name, version or license, in any case", () => {
  const all = [
    { name: "react", version: "19.3.1", license: "MIT" },
    { name: "pdfjs-dist", version: "6.5.438", license: "Apache-2.0" },
  ];
  const names = (query: string) => searchNotices(all, query).map(({ name }) => name);
  expect(names(" ")).toEqual(["react", "pdfjs-dist"]);
  expect(names("React mit")).toEqual(["react"]);
  expect(names("apache 6.5")).toEqual(["pdfjs-dist"]);
  expect(names("react apache")).toEqual([]);
});
