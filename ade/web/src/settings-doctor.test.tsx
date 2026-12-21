import { readFileSync } from "node:fs";
import { join } from "node:path";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { diagnosticsSections } from "./diagnostics-settings";
import { DOCTOR_SEARCH, DOCTOR_SECTION, withDoctor } from "./settings-doctor";
import { searchSettings } from "./settings-search";
import {
  builtInSections,
  mergeSections,
  sectionLabel,
  sectionSearchItems,
  settingsNavGroups,
  type SettingsSectionContext,
  type SettingsSectionDefinition,
} from "./settings-sections";

const nothing = () => undefined;
const context: SettingsSectionContext = {
  project: undefined,
  chatProject: undefined,
  hash: "",
  close: nothing,
  open: nothing,
};
const plain: SettingsSectionDefinition = {
  id: "diagnostics",
  title: "Diagnostics",
  group: "more",
  icon: "wrench",
  scope: "device",
  aliases: ["maintenance"],
  search: [{ id: "triage", title: "Triage" }],
  render: () => <p>Rows of the section</p>,
};
const drawn = (content: ReactNode) =>
  renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{content}</QueryClientProvider>);

describe("Doctor in Settings", () => {
  test("it sits under Diagnostics, where T3 Code's Maintenance lists its database storage", () => {
    expect(DOCTOR_SECTION).toBe("diagnostics");
    expect(builtInSections({ project: false }).some((section) => section.id === DOCTOR_SECTION)).toBe(true);
  });

  test("a section with Doctor stays what it is and draws the report after its own content", () => {
    const section = withDoctor(plain);
    expect(section).toMatchObject({
      id: "diagnostics",
      title: "Diagnostics",
      group: "more",
      icon: "wrench",
      scope: "device",
      aliases: ["maintenance"],
    });
    // Another file draws the report; until it is read the section says what it waits for.
    expect(drawn(section.render?.(context))).toMatch(
      /^<p>Rows of the section<\/p><p role="status"[^>]*>Checking the store…<\/p>$/,
    );
  });

  test("a section that draws nothing of its own still gets the report", () => {
    const { render: _, ...bare } = plain;
    expect(drawn(withDoctor(bare).render?.(context))).toMatch(/^<p role="status"[^>]*>Checking the store…<\/p>$/);
  });

  test("the search knows the report's three sections by the ids of their elements, after the section's own rows", () => {
    expect(withDoctor(plain).search?.map((row) => row.id)).toEqual([
      "triage",
      "doctor-database",
      "doctor-repairs",
      "doctor-accounts",
    ]);
    expect(DOCTOR_SEARCH.map((row) => [row.id, row.title])).toEqual([
      ["doctor-database", "Database"],
      ["doctor-repairs", "Repairs"],
      ["doctor-accounts", "Accounts"],
    ]);
    // Each is an element doctor-settings.tsx draws under that id and that title.
    const source = readFileSync(join(import.meta.dirname, "doctor-settings.tsx"), "utf8");
    for (const row of DOCTOR_SEARCH) {
      expect(row.targetId, row.id).toBeUndefined();
      expect(source, row.id).toContain(`id="${row.id}"`);
      expect(source, row.title).toContain(`title={t("${row.title}")}`);
    }
  });

  test("with the app's diagnostics sections every row keeps an id of its own, and Diagnostics its place", () => {
    const sections = mergeSections<SettingsSectionDefinition>(
      builtInSections({ project: true }),
      diagnosticsSections({ command: ["codex"], openSession: nothing }).map((section) =>
        section.id === DOCTOR_SECTION ? withDoctor(section) : section,
      ),
    );
    const items = sectionSearchItems(sections);
    expect(new Set(items.map((item) => item.id)).size).toBe(items.length);
    const known = new Set(sections.map((section) => section.id));
    for (const item of items) expect(known.has(item.section), item.id).toBe(true);
    expect(
      settingsNavGroups(sections)
        .at(-1)
        ?.sections.map((section) => section.title),
    ).toEqual(["Diagnostics", "Labs", "About"]);

    const english = { label: (id: string) => sectionLabel(sections, id), translate: (source: string) => source };
    const found = (query: string) => searchSettings(query, items, english).map((item) => item.id);
    expect(found("reclaim")).toEqual(["doctor-repairs"]);
    expect(found("doctor accounts")).toEqual(["doctor-accounts"]);
    expect(found("database")[0]).toBe("doctor-database");
    expect(found("triage")[0]).toBe("triage");
    for (const id of ["doctor-database", "doctor-repairs", "doctor-accounts"])
      expect(items.find((item) => item.id === id)?.section, id).toBe("diagnostics");
  });
});
