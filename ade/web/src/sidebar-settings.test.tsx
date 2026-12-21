// The sidebar's settings, rendered to a string: the footer's navigation entries, the snooze options with what each
// one means today, and the thread and Labs switches, with T3 Code's names. settings-page.tsx mounts them.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DEFAULT_PREFS, DEFAULT_SNOOZE_PRESETS, type SnoozePresetSetting } from "./sidebar-model";
import {
  NAVIGATION_DESCRIPTION,
  NavigationEntries,
  SidebarConfirmationSettings,
  SidebarLabsSettings,
  SidebarThreadSettings,
  SnoozePresetList,
} from "./sidebar-settings";

const NOW = new Date(2026, 11, 16, 10, 0);
const noop = () => {};
const html = (node: ReactNode) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#x27;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/\s+/g, " ")
    .trim();
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);

describe("navigation entries (NAV-21, NAV-22)", () => {
  it("counts the optional entries that show and offers no reset while all show", () => {
    const markup = html(<NavigationEntries hidden={[]} onChange={noop} />);
    expect(text(markup)).toContain("3 of 3 on");
    expect(labels(markup)).toContain("Navigation entries: 3 of 3 on");
    expect(labels(markup)).not.toContain("Show all navigation entries");
  });

  it("offers Show all navigation entries once one is hidden", () => {
    const markup = html(<NavigationEntries hidden={["issues"]} onChange={noop} />);
    expect(text(markup)).toContain("2 of 3 on");
    expect(labels(markup)).toContain("Show all navigation entries");
  });

  it("says Settings always stays", () => {
    expect(NAVIGATION_DESCRIPTION).toBe(
      "Choose which links appear in the sidebar. Settings always stays visible. Saved on this device.",
    );
  });
});

describe("snooze options (BAR-37)", () => {
  const list = (presets: SnoozePresetSetting[]) =>
    html(<SnoozePresetList presets={presets} now={NOW} onChange={noop} />);

  it("labels each option by what its menu entry says today, and the menu's order", () => {
    const markup = list(DEFAULT_SNOOZE_PRESETS);
    expect(labels(markup)).toContain("Snooze option 1");
    expect(labels(markup)).toContain("Remove snooze option 5");
    expect(text(markup)).toContain("In 1 hour");
    expect(text(markup)).toContain(
      "Menu now: In 1 hour · In 3 hours · This evening · Tomorrow · Next week · Indefinitely",
    );
    expect(text(markup)).toContain("Add option");
  });

  it("notes a today option that has passed, a duplicate and a repeated time", () => {
    const evening = new Date(2026, 11, 16, 19, 0);
    const markup = html(
      <SnoozePresetList
        presets={[
          { kind: "at", day: "today", time: "18:00" },
          { kind: "after", minutes: 60 },
          { kind: "after", minutes: 60 },
          { kind: "at", day: "today", time: "20:00" },
        ]}
        now={evening}
        onChange={noop}
      />,
    );
    expect(text(markup)).toContain("Passed for today");
    expect(text(markup)).toContain("Duplicate of an option above");
    expect(text(markup)).toContain("Same time as an option above");
  });

  it("stops at eight and says so; with none the menus still offer Indefinitely, as T3 Code's", () => {
    const eight = Array.from({ length: 8 }, (_, index) => ({ kind: "after", minutes: 60 * (index + 1) }) as const);
    const full = list(eight);
    expect(full).toContain('aria-disabled="true"');
    expect(text(full)).toContain("Up to 8 options");
    expect(text(list([]))).toContain("Menu now: Indefinitely");
  });
});

describe("thread settings (BAR-25, BAR-29, BAR-34, BAR-35, BAR-40, BAR-42)", () => {
  it("names each switch as T3 Code does and shows its state", () => {
    const markup = html(<SidebarThreadSettings prefs={DEFAULT_PREFS} set={noop} now={NOW} />);
    for (const name of [
      "Working section",
      "Auto-settle inactive threads",
      "Days of inactivity before auto-settle",
      "Keep threads with a PR",
      "Auto-settle merged threads",
    ])
      expect(labels(markup)).toContain(name);
    expect(text(markup)).toContain("Snooze options");
    expect(markup).toContain('value="7"');
  });

  it("hides the days while auto-settle is off", () => {
    const markup = html(
      <SidebarThreadSettings prefs={{ ...DEFAULT_PREFS, autoSettleAfterDays: null }} set={noop} now={NOW} />,
    );
    expect(labels(markup)).not.toContain("Days of inactivity before auto-settle");
  });

  it("asks before deleting by default and not before unpinning or archiving", () => {
    const markup = html(<SidebarConfirmationSettings prefs={DEFAULT_PREFS} set={noop} />);
    const state = (name: string) =>
      new RegExp(
        `aria-checked="(true|false)"[^>]*aria-label="${name}"|aria-label="${name}"[^>]*aria-checked="(true|false)"`,
      ).exec(markup);
    const checked = (name: string) => {
      const found = state(name);
      return (found?.[1] ?? found?.[2]) === "true";
    };
    expect(checked("Unpin confirmation")).toBe(false);
    expect(checked("Archive confirmation")).toBe(false);
    expect(checked("Delete confirmation")).toBe(true);
  });
});

describe("Labs (BAR-55, BAR-56, BAR-58, BAR-62)", () => {
  it("offers the boring sidebar and thread groups, each sub-option only under its switch", () => {
    const off = html(<SidebarLabsSettings prefs={DEFAULT_PREFS} set={noop} />);
    expect(labels(off)).toEqual(expect.arrayContaining(["Boring sidebar (group by project)", "Thread groups"]));
    expect(labels(off)).not.toContain("Two-line folder rows");
    expect(labels(off)).not.toContain("Group color background");
    const on = html(<SidebarLabsSettings prefs={{ ...DEFAULT_PREFS, boring: true, groupsEnabled: true }} set={noop} />);
    expect(labels(on)).toEqual(expect.arrayContaining(["Two-line folder rows", "Group color background"]));
  });
});
