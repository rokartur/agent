// Settings → Keybindings: where the page is listed, what the search and links know of it, and the text its editor
// translates from its model.
import { describe, expect, test } from "vitest";
import { COMMANDS, RULE_CONTEXT } from "./keys";
import { keyState, MAX_KEYBINDING_WHEN_LENGTH, whenError } from "./keys-rules";
import { groupRows, keyRows } from "./keys-settings-model";
import {
  keybindingAnchor,
  keybindingRowSelector,
  KEYBINDING_MESSAGES,
  KEYBINDINGS_SECTION,
  keybindingsSection,
} from "./settings-keybindings";
import { resolveSettingsLocation } from "./settings-routes";
import { searchSettings, type SettingsSearchItem } from "./settings-search";
import {
  builtInSections,
  mergeSections,
  sectionLabel,
  sectionSearchItems,
  settingsNavGroups,
} from "./settings-sections";

const sections = mergeSections(builtInSections({ project: true }), [keybindingsSection]);
const items = sectionSearchItems(sections);
const english = { label: (id: string) => sectionLabel(sections, id), translate: (source: string) => source };
const ids = (found: readonly SettingsSearchItem[]) => found.map((item) => item.id);
const find = (query: string) => ids(searchSettings(query, items, english));
const to = (target: string) => resolveSettingsLocation(target, sections, items);

describe("Settings → Keybindings", () => {
  test("is listed where T3 Code lists it: in Preferences right before Voice, as this computer's own page", () => {
    const preferences = settingsNavGroups(sections)[0]!.sections.map((section) => section.title);
    expect(preferences).toEqual(["General", "Appearance", "Chat", "Notifications", "Keybindings", "Voice"]);
    expect(keybindingsSection).toMatchObject({
      id: "keybindings",
      title: "Keybindings",
      group: "preferences",
      icon: "keyboard",
      scope: "device",
    });
    expect(KEYBINDINGS_SECTION).toBe("keybindings");
    expect(keybindingsSection.render).toBeTypeOf("function");
  });

  test("the search finds the page by T3 Code's words for it, shortcuts among them", () => {
    for (const query of ["keybindings", "shortcuts", "keyboard shortcuts", "hotkeys", "bindings json"])
      expect(find(query)[0], query).toBe("keybindings");
    expect(items.find((item) => item.id === "keybindings")).toMatchObject({
      section: "keybindings",
      title: "Keybindings",
    });
  });

  test("every command is a result of its own after the page's rows: by its name, its id and its default key", () => {
    const commands = items.filter((item) => item.id.startsWith("keybinding-"));
    expect(ids(commands).toSorted()).toEqual(COMMANDS.map((command) => keybindingAnchor(command.id)).toSorted());
    for (const item of commands) expect(item, item.id).toMatchObject({ section: "keybindings", secondary: true });
    expect(new Set(ids(items)).size).toBe(items.length);

    expect(find("toggle sidebar")).toContain("keybinding-ade::ToggleSidebar");
    expect(find("ade::ToggleSidebar")).toEqual(["keybinding-ade::ToggleSidebar"]);
    // The default key in T3 Code's words, as keybindings.json writes it.
    expect(find("mod+b")).toContain("keybinding-ade::ToggleSidebar");
    // The page's own row comes first, though the command's name matches the words better.
    expect(find("keyboard shortcuts")).toEqual(["keybindings", "keybinding-ade::ShowShortcuts"]);
  });

  test("links open the page by T3 Code's path and by its names, and a command's row from any path", () => {
    for (const target of [
      "/settings/keybindings",
      "#/settings/keybindings",
      "Keybindings",
      "Shortcuts",
      "Keyboard shortcuts",
      "/settings/shortcuts",
    ])
      expect(to(target), target).toEqual({ section: "keybindings", hash: "" });
    for (const target of [
      "/settings/keybindings#keybinding-ade::ToggleSidebar",
      "/settings/general#keybinding-ade::ToggleSidebar",
    ])
      expect(to(target), target).toEqual({ section: "keybindings", hash: "keybinding-ade::ToggleSidebar" });
    expect(to("/settings/general#keybindings")).toEqual({ section: "keybindings", hash: "keybindings" });
  });

  test("a command's link names the row the editor marks with that command, which has no id of its own", () => {
    expect(keybindingRowSelector("keybinding-ade::ToggleSidebar")).toBe('[data-keybinding-row="ade::ToggleSidebar"]');
    expect(keybindingRowSelector('keybinding-a"b\\c')).toBe('[data-keybinding-row="a\\"b\\\\c"]');
    for (const other of ["keybindings", "keybinding-", "time-format", ""])
      expect(keybindingRowSelector(other), other).toBeNull();

    const asked: string[] = [];
    const row = {} as HTMLElement;
    const root = {
      querySelector: (selector: string) => {
        asked.push(selector);
        return row;
      },
    } as unknown as HTMLElement;
    expect(keybindingsSection.locate?.(root, "keybinding-ade::ToggleSidebar")).toBe(row);
    // Any other hash is an element's id, which the page finds by itself.
    expect(keybindingsSection.locate?.(root, "keybindings")).toBeNull();
    expect(asked).toEqual(['[data-keybinding-row="ade::ToggleSidebar"]']);
  });

  test("the text the editor translates from its model is marked for the catalogs", () => {
    const groups = groupRows(keyRows(keyState(null, RULE_CONTEXT))).map((group) => group.title);
    expect(groups.length).toBeGreaterThan(3);
    for (const title of groups) expect(KEYBINDING_MESSAGES, title).toContain(title);
    for (const expression of ["a &&", "(", "x".repeat(MAX_KEYBINDING_WHEN_LENGTH + 1)]) {
      const error = whenError(expression);
      expect(error, expression).not.toBe("");
      expect(KEYBINDING_MESSAGES, expression).toContain(error);
    }
  });
});
