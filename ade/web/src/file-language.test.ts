import { StreamLanguage } from "@codemirror/language";
import { tagHighlighter, tags, highlightTree } from "@lezer/highlight";
import { expect, test } from "vitest";
import { languageOf } from "./file-language";

const names = tagHighlighter([
  { tag: tags.comment, class: "comment" },
  { tag: tags.string, class: "string" },
  { tag: tags.keyword, class: "keyword" },
  { tag: tags.number, class: "number" },
]);

async function colored(path: string, code: string) {
  const language = await languageOf(path);
  if (!(language instanceof StreamLanguage)) throw new Error(`${path} has no grammar`);
  const found: [string, string][] = [];
  highlightTree(language.parser.parse(code), names, (from, to, name) => found.push([code.slice(from, to), name]));
  return found;
}

test("a language CodeMirror lacks has the colors of its grammar, over several lines too", async () => {
  const terraform = await colored("infra/main.tf", '/* one\n\ntwo */\nvariable "a" {\n  default = 12\n}\n');
  expect(terraform).toContainEqual(["two */", "comment"]);
  expect(terraform).toContainEqual(["12", "number"]);
  expect(await colored("lib/a.ex", 'def go, do: "text"')).toContainEqual(["def", "keyword"]);
});

test("a file is known by its name in any folder", async () => {
  for (const path of ["a.svelte", "a.graphql", "a.prisma", "a.nix", "a.zig", "a.astro", "a.mdx", "a.fish", "a.bat"])
    expect(await languageOf(`src/${path}`), path).toBeInstanceOf(StreamLanguage);
  expect(await languageOf("app/Makefile")).toBeInstanceOf(StreamLanguage);
  expect(await languageOf("app/Dockerfile")).toBeDefined();
  expect(await languageOf("app/notes.unknown")).toBeUndefined();
});
