import { search, SearchQuery } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import { expect, test } from "vitest";
import { countMatches } from "./file-editor-find";

const state = EditorState.create({
  doc: "one two\nOne three\nones",
  selection: { anchor: 8, head: 11 },
  extensions: search(),
});

test("counts the matches and says which one is selected", () => {
  expect(countMatches(state, new SearchQuery({ search: "one" }))).toEqual({ active: 2, total: 3 });
  expect(countMatches(state, new SearchQuery({ search: "one", caseSensitive: true }))).toEqual({ active: 0, total: 2 });
  expect(countMatches(state, new SearchQuery({ search: "one", wholeWord: true }))).toEqual({ active: 2, total: 2 });
});

test("a half written expression finds nothing, and no text has not looked", () => {
  expect(countMatches(state, new SearchQuery({ search: "(on", regexp: true }))).toEqual({ active: 0, total: 0 });
  expect(countMatches(state, new SearchQuery({ search: "" }))).toBeNull();
});
