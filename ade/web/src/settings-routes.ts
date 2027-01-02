// Where a settings link lands: `/settings/<section>#<row>` as T3 Code writes it, the names the app already opens
// Settings with, and the paths that were renamed since. An unknown path goes to General.
// The renamed paths and the anchor redirect are adapted from T3 Code,
// apps/web/src/components/settings/settingsSearch.ts and apps/web/src/routes/_chat.settings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { SettingsSearchItem } from "./settings-search";
import { GENERAL_SECTION, type SettingsSectionMeta } from "./settings-sections";

export interface SettingsLocation {
  readonly section: string;
  /** The row or anchor to reveal, without `#`; empty for the top of the section. */
  readonly hash: string;
}

/** Paths T3 Code renamed. Each lands on the new name when a section has it. */
const RENAMED_SETTINGS_PATHS: ReadonlyMap<string, string> = new Map([
  ["integrations", "browser"],
  ["storage", "maintenance"],
]);

/** Anchors of rows that became sections of their own, or that moved with their section. */
const MOVED_SECTION_ANCHORS: ReadonlyMap<string, string> = new Map([
  ["about", "about"],
  ["install", "diagnostics-details"],
  ["recent-log", "diagnostics-details"],
]);

const key = (text: string) => text.trim().toLowerCase();

function sectionLookup(sections: readonly SettingsSectionMeta[]) {
  const byId = new Map<string, string>();
  const byName = new Map<string, string>();
  for (const section of sections) byId.set(key(section.id), section.id);
  for (const section of sections) {
    for (const name of [section.title, ...(section.aliases ?? [])])
      if (!byName.has(key(name))) byName.set(key(name), section.id);
  }
  // A section registered under a name wins over another's alias or title.
  return (name: string) => byId.get(key(name)) ?? byName.get(key(name));
}

function decoded(text: string) {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

/** The path and the anchor of `target`: the hash router's own `#/` is not an anchor, and a query is dropped. */
function parts(target: string) {
  const text = target.trim().replace(/^#(?=\/)/, "");
  const at = text.indexOf("#");
  const path = (at < 0 ? text : text.slice(0, at)).split("?")[0]!;
  return { path, hash: at < 0 ? "" : decoded(text.slice(at + 1)).trim() };
}

/** The section and row `target` names: a path, a path with an anchor, or a section's name. */
export function resolveSettingsLocation(
  target: string | undefined,
  sections: readonly SettingsSectionMeta[],
  items: readonly SettingsSearchItem[],
): SettingsLocation {
  const { path, hash } = parts(target ?? "");
  const find = sectionLookup(sections);
  const fallback = find(GENERAL_SECTION) ?? sections[0]?.id ?? GENERAL_SECTION;
  const segments = path.split("/").filter(Boolean);
  // `/settings/<id>`; anything else is a name the app passes, such as "Scheduled tasks".
  const name = key(segments[0] ?? "") === "settings" ? segments.slice(1).join("/") : decoded(path);
  const direct = name ? (find(name) ?? find(RENAMED_SETTINGS_PATHS.get(key(name)) ?? "")) : fallback;

  const item = hash ? items.find((candidate) => candidate.id === hash || candidate.targetId === hash) : undefined;
  // A row that moved to another section takes an old link with it.
  const moved = (item ? find(item.section) : undefined) ?? find(MOVED_SECTION_ANCHORS.get(hash) ?? "");
  // A row another file draws has no element of its own: the link lands on the element that holds it.
  const anchor = item?.id === hash ? (item.targetId ?? hash) : hash;
  if (direct) return { section: moved ?? direct, hash: anchor };
  // An unknown path keeps only an anchor that names a row.
  return moved ? { section: moved, hash: anchor } : { section: fallback, hash: "" };
}

/** The location as T3 Code's path. */
export function settingsPath(location: SettingsLocation): string {
  return `/settings/${location.section}${location.hash ? `#${location.hash}` : ""}`;
}
