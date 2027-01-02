import { expect, test } from "vitest";
import type { SettingField, SettingsView } from "./ipc";
import { PLACED_KEYS, keyWords } from "./settings-keys";
import { resolveSettingsLocation } from "./settings-routes";
import { builtInSearchItems, builtInSections, generatedSearchItems, sectionOfRemote } from "./settings-sections";

const sections = builtInSections({ phones: true });
const items = builtInSearchItems();
const at = (target: string) => resolveSettingsLocation(target, sections, items);

test("the pages that were folded into another still open there", () => {
  const moved = {
    notifications: "general",
    "mcp-servers": "tools",
    wake: "threads",
    scripts: "projects",
    storage: "maintenance",
    beta: "labs",
    "Source control": "source-control",
  };
  for (const [old, section] of Object.entries(moved)) expect(at(old).section, old).toBe(section);
  expect(at("/settings/mcp-servers").section).toBe("tools");
});

test("a link to a row that moved opens the page the row is on", () => {
  expect(at("/settings/general#diff-layout")).toEqual({ section: "diffs", hash: "diff-layout" });
  expect(at("#/settings/general#hide-whitespace-changes").section).toBe("diffs");
});

test("a row that can be folded away is found by the row that unfolds it", () => {
  expect(at("/settings/threads#keep-threads-with-pull-requests").hash).toBe("auto-settle-inactive-threads");
});

const field = (...path: string[]): SettingField => ({
  path,
  label: path[0]!,
  kind: "text",
  choices: [],
  value: "",
  own: "",
  set_here: false,
  marker: "",
  locked: false,
});

test("a linked computer's agents and background switches have a page", () => {
  const pages = [
    { title: "General", fields: [field("keep_awake"), field("resume_on_start"), field("run_in_background")] },
    { title: "Agents", fields: [field("agents", "claude", "mode")] },
  ];
  const drawn = (id: string) =>
    sectionOfRemote(
      sections.find((section) => section.id === id)!,
      pages,
    );
  expect(drawn("maintenance").keys).toEqual(pages[0]!.fields);
  expect(drawn("threads").pages).toEqual([pages[1]]);
});

test("the skills hidden from the composer can be found and brought back", () => {
  const view = {
    pages: [{ title: "General", note: null, fields: [field("hidden_skills")] }],
  } as unknown as SettingsView;
  expect(generatedSearchItems(view, sections)).toMatchObject([{ id: "setting-hidden_skills", section: "chat" }]);
});

test("an unknown path opens General", () => {
  expect(at("/settings/nothing-like-this#nor-this")).toEqual({ section: "general", hash: "" });
});

test("each key of settings.json with a home of its own names a page there is", () => {
  const ids = new Set(sections.map((section) => section.id));
  // Browser is handed to the page by the app.
  ids.add("browser");
  for (const key of PLACED_KEYS) expect(ids, key).toContain(keyWords(key.split("."))!.section);
});
