// The sidebar's model, kept apart from React so it can be tested alone. It follows T3 Code 0.1.18 (6517, MIT):
// `packages/client-runtime/src/state/threadList.ts` for the sections and shelves, `threadSettled.ts` for snoozes,
// `apps/web/src/components/threadActionMenu.logic.ts` for the menus, `packages/shared/src/projectMonogram.ts` and the
// defaults of `packages/contracts/src/settings.ts`. ADE's own rows come from ade-core's sidebar module; what T3 keeps
// per thread and ADE has no field for lives in the session's `sidebar` extension, written by `sidebar_views`.
import { interpolate, msg, translate, type LocaleState, type Translate } from "./internationalization";
import type { Row, SidebarGroup, Status } from "./ipc";
import type { SessionView_Serialize } from "./sidebar-bindings";

export const UNDO_MS = 5000;
export const SETTLED_INITIAL_COUNT = 10;
export const SETTLED_PAGE_COUNT = 25;
export const FOLDER_PREVIEW_COUNT = 6;
export const MAX_SNOOZE_PRESETS = 8;
export const MAX_SNOOZE_PRESET_MINUTES = 43_200;
export const SNOOZE_UNITS = [
  { value: "minutes", label: msg("Minutes") },
  { value: "hours", label: msg("Hours") },
  { value: "days", label: msg("Days") },
] as const;
export const INDEFINITE_SNOOZE_UNTIL = "9999-12-31T23:59:59.000Z";
export const LOCAL_ENVIRONMENT = "local";
const DAY_MS = 86_400_000;

// ---------------------------------------------------------------------------------------------------------------
// Session state the index keeps beside core's rows.

/** A session's `sidebar` extension in the index: what T3 keeps per thread and ADE's own record has no field for. */
export type SessionSidebar = {
  /** ISO time the snooze ends; `INDEFINITE_SNOOZE_UNTIL` waits for a hand. Absent on a snooze older than this field. */
  snoozedUntil?: string;
  snoozedAt?: string;
  settledAt?: string;
  /** The session was running when it was settled, so its turn does not reopen it. */
  settledRunning?: boolean;
  group?: string;
  /** Taken out of its group by hand: a fork's group does not take it back. */
  groupRemoved?: boolean;
  autoSettle?: "never";
  tags?: string[];
  /** A discarded draft waits out its undo before its session is deleted. */
  discardedAt?: string;
  /** The snooze ended: the row says Woke until the thread is opened. */
  wokeAt?: string;
  [key: string]: unknown;
};

/** One session as `sidebar_views_state` reports it (`sidebar-bindings.ts`), its `sidebar` extension read by T3's names. */
export type SessionView = Omit<SessionView_Serialize, "sidebar"> & { sidebar: SessionSidebar };

/** A core row with the state kept beside it. Core's `children` count becomes `childCount`; `children` holds the rows. */
export type ThreadRow = Omit<Row, "children"> & {
  /** How many rows core nests under it: listed, folded away, or a crew that stays quiet. */
  childCount: number;
  /** Listed in core's Drafts group: a draft with no prompt yet. */
  draft: boolean;
  /** Its project is hidden; listed only while hidden projects show. */
  hiddenProject: boolean;
  info?: SessionView;
  /** The nested rows core lists after it: a coordinator's crew or a session's children. */
  children: ThreadRow[];
};

export type ListSection = "drafts" | "pinned" | "active" | "working" | "snoozed" | "settled" | "archived" | "hidden";

// ---------------------------------------------------------------------------------------------------------------
// Device preferences, stored under `sidebar` in `settings.json` by T3's own names.

export type SnoozeDay =
  | "today"
  | "tomorrow"
  | "monday"
  | "tuesday"
  | "wednesday"
  | "thursday"
  | "friday"
  | "saturday"
  | "sunday";
export type SnoozePresetSetting = { kind: "after"; minutes: number } | { kind: "at"; day: SnoozeDay; time: string };
export type NavEntry = "pullRequests" | "issues" | "usage";
export type ProjectSort = "updated_at" | "created_at" | "manual";
export type ThreadSort = "updated_at" | "created_at";
export type GroupingMode = "repository" | "repository_path" | "separate";
export type ThreadGroup = { id: string; name: string; icon: string | null; color: string | null; collapsed: boolean };
export type Shelves = { working: boolean; snoozed: boolean; settled: boolean };

export const DEFAULT_SNOOZE_PRESETS: SnoozePresetSetting[] = [
  { kind: "after", minutes: 60 },
  { kind: "after", minutes: 180 },
  { kind: "at", day: "today", time: "18:00" },
  { kind: "at", day: "tomorrow", time: "09:00" },
  { kind: "at", day: "monday", time: "09:00" },
];

/** A named set of projects the sidebar can be narrowed to in one click. */
export type Space = { name: string; projects: string[] };

export type SidebarPrefs = {
  pullRequestCards: boolean;
  workingShelf: boolean;
  boring: boolean;
  multiline: boolean;
  groupsEnabled: boolean;
  groupTint: boolean;
  confirmUnpin: boolean;
  confirmArchive: boolean;
  confirmDelete: boolean;
  snoozePresets: SnoozePresetSetting[];
  autoSettleAfterDays: number | null;
  autoSettleOnMerge: boolean;
  autoSettleKeepPullRequests: boolean;
  projectSort: ProjectSort;
  threadSort: ThreadSort;
  grouping: GroupingMode;
  groupingOverrides: Record<string, GroupingMode>;
  rowLayout: import("./sidebar-layout").StoredLayout;
  rowLayoutSetAt: string;
  hiddenTags: string[];
  hideTagged: boolean;
  hiddenNavigation: NavEntry[];
  projectScope: string[];
  rememberedScope: string[];
  spaces: Space[];
  hiddenEnvironments: string[];
  shelves: Shelves;
  collapsedFolders: string[];
  projectOrder: string[];
  groups: ThreadGroup[];
  /** A project's icon: an emoji, a monogram or an image path, by project directory. */
  projectIcons: Record<string, string>;
  /** Keys this build does not know, kept so a newer or older build finds them. */
  extra: Record<string, unknown>;
};

type Field = Exclude<keyof SidebarPrefs, "extra">;
export type PrefField = Field;
type Parse<T> = (value: unknown) => T | undefined;

const bool: Parse<boolean> = (value) => (typeof value === "boolean" ? value : undefined);
const string: Parse<string> = (value) => (typeof value === "string" ? value : undefined);
const strings: Parse<string[]> = (value) =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : undefined;
const oneOf =
  <T extends string>(...choices: T[]): Parse<T> =>
  (value) =>
    choices.includes(value as T) ? (value as T) : undefined;
const record =
  <T>(each: Parse<T>): Parse<Record<string, T>> =>
  (value) => {
    if (!value || typeof value !== "object" || Array.isArray(value)) return undefined;
    const out: Record<string, T> = {};
    for (const [key, item] of Object.entries(value)) {
      const parsed = each(item);
      if (parsed !== undefined) out[key] = parsed;
    }
    return out;
  };
const days: Parse<number | null> = (value) =>
  value === null
    ? null
    : Number.isInteger(value) && (value as number) >= 1 && (value as number) <= 90
      ? (value as number)
      : undefined;
const presets: Parse<SnoozePresetSetting[]> = (value) =>
  Array.isArray(value) && validateSnoozePresets(value as SnoozePresetSetting[]) === null
    ? (value as SnoozePresetSetting[]).map((preset) => ({ ...preset }))
    : undefined;
const shelves: Parse<Shelves> = (value) => {
  if (!value || typeof value !== "object") return undefined;
  const each = value as Record<string, unknown>;
  return { working: each.working !== false, snoozed: each.snoozed === true, settled: each.settled === true };
};
const groups: Parse<ThreadGroup[]> = (value) =>
  Array.isArray(value)
    ? value.flatMap((item) => {
        if (!item || typeof item !== "object") return [];
        const group = item as Record<string, unknown>;
        if (typeof group.id !== "string" || typeof group.name !== "string" || !group.name.trim()) return [];
        return [
          {
            ...group,
            id: group.id,
            name: group.name,
            icon: typeof group.icon === "string" ? group.icon : null,
            color: typeof group.color === "string" ? group.color : null,
            collapsed: group.collapsed === true,
          } as ThreadGroup,
        ];
      })
    : undefined;

const spaces: Parse<Space[]> = (value) =>
  Array.isArray(value)
    ? value.flatMap((item) => {
        const space = item as Record<string, unknown> | null;
        const projects = strings(space?.projects);
        return typeof space?.name === "string" && space.name.trim() && projects?.length
          ? [{ name: space.name, projects }]
          : [];
      })
    : undefined;

/** Each preference: its key under `sidebar` in `settings.json` (T3's setting name where T3 has one), parser, default. */
const SPEC: { [K in Field]: [string, Parse<SidebarPrefs[K]>, SidebarPrefs[K]] } = {
  pullRequestCards: ["pullRequestCards", bool, false],
  workingShelf: ["sidebarWorkingShelfEnabled", bool, true],
  boring: ["boringSidebarEnabled", bool, false],
  multiline: ["boringSidebarMultilineRows", bool, true],
  groupsEnabled: ["threadGroupsEnabled", bool, false],
  groupTint: ["sidebarThreadGroupTint", bool, false],
  confirmUnpin: ["confirmThreadUnpin", bool, false],
  confirmArchive: ["confirmThreadArchive", bool, false],
  confirmDelete: ["confirmThreadDelete", bool, true],
  snoozePresets: ["snoozePresets", presets, DEFAULT_SNOOZE_PRESETS],
  autoSettleAfterDays: ["sidebarAutoSettleAfterDays", days, 7],
  autoSettleOnMerge: ["sidebarAutoSettleOnMerge", bool, true],
  autoSettleKeepPullRequests: ["sidebarAutoSettleKeepPullRequests", bool, false],
  projectSort: ["sidebarProjectSortOrder", oneOf<ProjectSort>("updated_at", "created_at", "manual"), "updated_at"],
  threadSort: ["sidebarThreadSortOrder", oneOf<ThreadSort>("updated_at", "created_at"), "updated_at"],
  grouping: [
    "sidebarProjectGroupingMode",
    oneOf<GroupingMode>("repository", "repository_path", "separate"),
    "repository",
  ],
  groupingOverrides: [
    "sidebarProjectGroupingOverrides",
    record(oneOf<GroupingMode>("repository", "repository_path", "separate")),
    {},
  ],
  rowLayout: ["sidebarRowLayout", record<string | string[]>((value) => string(value) ?? strings(value)), {}],
  rowLayoutSetAt: ["sidebarRowLayoutSetAt", string, ""],
  hiddenTags: ["hiddenThreadTags", strings, []],
  hideTagged: ["hideTaggedThreads", bool, false],
  hiddenNavigation: [
    "hiddenNavigationEntries",
    (value) => strings(value)?.filter((entry): entry is NavEntry => (NAV_ENTRIES as string[]).includes(entry)),
    [],
  ],
  projectScope: ["projectScope", strings, []],
  rememberedScope: ["rememberedProjectScope", strings, []],
  spaces: ["projectSpaces", spaces, []],
  hiddenEnvironments: ["hiddenEnvironments", strings, []],
  shelves: ["shelvesExpanded", shelves, { working: true, snoozed: false, settled: false }],
  collapsedFolders: ["collapsedProjectFolders", strings, []],
  projectOrder: ["projectOrder", strings, []],
  groups: ["threadGroups", groups, []],
  projectIcons: ["projectIcons", record(string), {}],
};

const FIELDS = Object.keys(SPEC) as Field[];
const KNOWN_KEYS = new Set(FIELDS.map((field) => SPEC[field][0]));

/** The preferences in `raw`, the device's `sidebar` object: a missing or invalid value takes its default. */
export function normalizePrefs(raw: unknown): SidebarPrefs {
  const source = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  const prefs = { extra: {} } as SidebarPrefs;
  for (const field of FIELDS) {
    const [key, parse, fallback] = SPEC[field] as [string, Parse<unknown>, unknown];
    const parsed = key in source ? parse(source[key]) : undefined;
    (prefs as Record<string, unknown>)[field] = parsed === undefined ? structuredClone(fallback) : parsed;
  }
  for (const [key, value] of Object.entries(source)) if (!KNOWN_KEYS.has(key)) prefs.extra[key] = value;
  return prefs;
}

export const DEFAULT_PREFS: SidebarPrefs = normalizePrefs(undefined);

/** The key and value one preference writes into the device's `sidebar` object. */
export function prefsPatch<K extends Field>(field: K, value: SidebarPrefs[K]) {
  return { key: SPEC[field][0], value: value as unknown };
}

// ---------------------------------------------------------------------------------------------------------------
// Snooze.

export type ResolvedSnoozePreset = { id: string; label: string; when: string; until: string };

const WEEKDAYS: Record<Exclude<SnoozeDay, "today" | "tomorrow">, number> = {
  sunday: 0,
  monday: 1,
  tuesday: 2,
  wednesday: 3,
  thursday: 4,
  friday: 5,
  saturday: 6,
};
const capitalized = (day: string) => day.charAt(0).toUpperCase() + day.slice(1);

function durationLabel(minutes: number, t: Translate) {
  if (minutes === 1440) return t("In 1 day");
  if (minutes % 1440 === 0) return t("In {count} days", { count: minutes / 1440 });
  if (minutes === 60) return t("In 1 hour");
  if (minutes % 60 === 0) return t("In {count} hours", { count: minutes / 60 });
  return minutes === 1 ? t("In 1 minute") : t("In {count} minutes", { count: minutes });
}

function daysAhead(setting: Extract<SnoozePresetSetting, { kind: "at" }>, now: Date) {
  if (setting.day === "today") return 0;
  if (setting.day === "tomorrow") return 1;
  return (WEEKDAYS[setting.day] - now.getDay() + 7) % 7 || 7;
}

function presetLabel(setting: SnoozePresetSetting, ahead: number, t: Translate) {
  if (setting.kind === "after") return durationLabel(setting.minutes, t);
  if (ahead === 0) {
    const hour = Number(setting.time.slice(0, 2));
    return hour < 12 ? t("This morning") : hour < 17 ? t("This afternoon") : t("This evening");
  }
  if (ahead === 1) return t("Tomorrow");
  if (setting.day === "monday") return t("Next week");
  if (setting.day === "today" || setting.day === "tomorrow") return "";
  return t(ahead === 7 ? `Next ${capitalized(setting.day)}` : capitalized(setting.day));
}

/** How moments are written: in the language and clock chosen in the app. */
type Written = Pick<LocaleState, "time" | "formattingLocale"> & { translate?: Translate };

/** One preset's wake, or null for a today option whose time has passed. */
export function resolveSnoozePreset(
  setting: SnoozePresetSetting,
  now: Date,
  written: Written,
): ResolvedSnoozePreset | null {
  let wake: Date;
  let ahead = 0;
  if (setting.kind === "after") {
    wake = new Date(now.getTime() + setting.minutes * 60_000);
  } else {
    ahead = daysAhead(setting, now);
    wake = new Date(
      now.getFullYear(),
      now.getMonth(),
      now.getDate() + ahead,
      Number(setting.time.slice(0, 2)),
      Number(setting.time.slice(3)),
    );
    if (wake.getTime() <= now.getTime()) return null;
  }
  const namesDay = setting.kind === "at" && !(ahead > 1 && setting.day === "monday");
  const weekOut = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 7);
  const day: Intl.DateTimeFormatOptions =
    wake < weekOut
      ? { weekday: "short" }
      : { month: "short", day: "numeric", year: wake.getFullYear() === now.getFullYear() ? undefined : "numeric" };
  const time = written.time(wake);
  return {
    id: setting.kind === "after" ? `after:${setting.minutes}` : `at:${setting.day}:${setting.time}`,
    label: presetLabel(setting, ahead, written.translate ?? interpolate),
    when:
      namesDay || wake.toDateString() === now.toDateString()
        ? time
        : `${wake.toLocaleDateString(written.formattingLocale, day)} ${time}`,
    until: wake.toISOString(),
  };
}

/** The snooze menu: soonest first, one row per wake minute, then Indefinitely. */
export function resolveSnoozePresets(
  now: Date,
  settings: SnoozePresetSetting[],
  written: Written,
): ResolvedSnoozePreset[] {
  const minute = (preset: ResolvedSnoozePreset) => Math.floor(Date.parse(preset.until) / 60_000);
  const seen = new Set<number>();
  return settings
    .flatMap((setting) => resolveSnoozePreset(setting, now, written) ?? [])
    .sort((a, b) => minute(a) - minute(b))
    .filter((preset) => !seen.has(minute(preset)) && !!seen.add(minute(preset)))
    .concat({
      id: "indefinite",
      label: (written.translate ?? interpolate)(msg("Indefinitely")),
      when: "",
      until: INDEFINITE_SNOOZE_UNTIL,
    });
}

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;

/** Why the presets cannot be saved, or null. */
export function validateSnoozePresets(list: SnoozePresetSetting[]): string | null {
  if (list.length > MAX_SNOOZE_PRESETS) return `Up to ${MAX_SNOOZE_PRESETS} options`;
  for (const [index, preset] of list.entries()) {
    if (!preset || typeof preset !== "object") return `Snooze option ${index + 1} is not valid.`;
    if (preset.kind === "after") {
      if (!Number.isInteger(preset.minutes) || preset.minutes < 1 || preset.minutes > MAX_SNOOZE_PRESET_MINUTES)
        return `Snooze option ${index + 1} must be between 1 minute and 30 days.`;
    } else if (preset.kind === "at") {
      if (preset.day !== "today" && preset.day !== "tomorrow" && !(preset.day in WEEKDAYS))
        return `Snooze option ${index + 1} needs a day.`;
      if (typeof preset.time !== "string" || !TIME.test(preset.time))
        return `Choose a valid time for snooze option ${index + 1}.`;
    } else {
      return `Snooze option ${index + 1} is not valid.`;
    }
  }
  return null;
}

export type CustomSnooze =
  | { kind: "date"; date: string; time: string }
  | { kind: "duration"; amount: number; unit: "minutes" | "hours" | "days" }
  | { kind: "indefinite" };

const UNIT_MINUTES = { minutes: 1, hours: 60, days: 1440 } as const;

/** The Custom snooze dialog's choice as a wake time, or the error it shows. */
export function customSnoozeUntil(choice: CustomSnooze, now: Date): { until: string } | { error: string } {
  if (choice.kind === "indefinite") return { until: INDEFINITE_SNOOZE_UNTIL };
  if (choice.kind === "duration") {
    if (!Number.isFinite(choice.amount) || choice.amount <= 0) return { error: msg("Enter a positive duration.") };
    return { until: new Date(now.getTime() + choice.amount * UNIT_MINUTES[choice.unit] * 60_000).toISOString() };
  }
  const date = /^(\d{4})-(\d{2})-(\d{2})$/.exec(choice.date);
  const time = TIME.exec(choice.time) ? choice.time : null;
  const wake = date && time ? new Date(+date[1]!, +date[2]! - 1, +date[3]!, +time.slice(0, 2), +time.slice(3)) : null;
  if (!wake || Number.isNaN(wake.getTime()) || wake.getTime() <= now.getTime())
    return { error: msg("Choose a valid date and time in the future.") };
  return { until: wake.toISOString() };
}

/** "Until 6:00 PM", "Until Thu 9:00 AM", or "Until woken" for a hand-woken snooze. */
export function snoozeWakeLabel(until: string | undefined, now: number, written: Written) {
  const t = written.translate ?? interpolate;
  if (!until || until === INDEFINITE_SNOOZE_UNTIL) return t("Until woken");
  const wake = new Date(until);
  if (Number.isNaN(wake.getTime())) return t("Until woken");
  const today = new Date(now).toDateString() === wake.toDateString();
  const day = today ? "" : `${wake.toLocaleDateString(written.formattingLocale, { weekday: "short" })} `;
  return t("Until {time}", { time: day + written.time(wake) });
}

export type SnoozePresetPreview = { label: string; when: string } | { text: string };

/** What each option of the settings list adds to the menu today, or why it adds nothing: T3's `SnoozePresetList`. */
export function snoozePresetPreviews(list: SnoozePresetSetting[], now: Date, written: Written): SnoozePresetPreview[] {
  const ids = new Set<string>();
  const wakes = new Set<string>();
  return list.map((setting) => {
    const resolved = resolveSnoozePreset(setting, now, written);
    if (resolved === null) return { text: msg("Passed for today") };
    if (ids.has(resolved.id)) return { text: msg("Duplicate of an option above") };
    if (wakes.has(resolved.until)) return { text: msg("Same time as an option above") };
    ids.add(resolved.id);
    wakes.add(resolved.until);
    return { label: resolved.label, when: resolved.when };
  });
}

// ---------------------------------------------------------------------------------------------------------------
// Rows and sections.

const time = (value: unknown) => {
  if (typeof value !== "string") return null;
  const parsed = Date.parse(value);
  return Number.isNaN(parsed) ? null : parsed;
};

/** A turn runs: the agent works, starts, or waits on the user mid-turn. */
export const isRunning = (status: Status) => status === "working" || status === "starting" || status === "needs_you";
/** What T3's Working shelf takes: running, or waiting on a pull request or background work. Waiting on the user is not working. */
export const isWorking = (status: Status) => status === "working" || status === "starting" || status === "waiting";
const ATTENTION: Status[] = ["needs_you", "failed", "done"];
const needsYou = (row: ThreadRow) => ATTENTION.includes(row.status) || !!row.info?.unread;

/** The rows core lists, with the state `sidebar_views_state` keeps beside them. */
export function threadRows(groups: SidebarGroup[], infos: SessionView[]): ThreadRow[] {
  const byId = new Map(infos.map((info) => [info.id, info]));
  const seen = new Set<string>();
  const out: ThreadRow[] = [];
  for (const group of groups) {
    const kind = group.kind;
    let parent: ThreadRow | undefined;
    for (const row of group.rows) {
      if (seen.has(row.id)) continue;
      seen.add(row.id);
      const { children: childCount, ...core } = row;
      const item: ThreadRow = {
        ...core,
        childCount,
        draft: kind.kind === "drafts",
        hiddenProject: kind.kind === "project" && kind.hidden,
        info: byId.get(row.id),
        children: [],
      };
      if (row.nested && parent) {
        parent.children.push(item);
        continue;
      }
      out.push(item);
      parent = item;
    }
  }
  return out;
}

/**
 * Core's groups without the bots' sessions under No project: the bot's own row leads to them. A pinned one stays, as
 * the user put it there. What such a session started and is no bot's own stays too, as a row of its own.
 */
export function withoutBotSessions(groups: SidebarGroup[], ofBots: ReadonlySet<string>): SidebarGroup[] {
  if (!ofBots.size) return groups;
  return groups.flatMap((group) => {
    // Core gives No project alone no letter.
    if (group.kind.kind !== "project" || group.kind.monogram) return [group];
    let hidden = false;
    const rows = group.rows.flatMap((row) => {
      if (ofBots.has(row.id) && row.section !== "pinned") {
        if (!row.nested) hidden = true;
        return [];
      }
      if (!row.nested) hidden = false;
      return [hidden ? { ...row, nested: false } : row];
    });
    return rows.length ? [{ ...group, rows }] : [];
  });
}

/** The machine an attached session's command names with `--on`, or null for this one. */
export function environmentOf(command: string[]): string | null {
  const machine = (name: string | undefined) => (name && name !== LOCAL_ENVIRONMENT ? name : null);
  for (const [index, arg] of command.entries()) {
    if (arg === "--on") return machine(command[index + 1]);
    if (arg.startsWith("--on=")) return machine(arg.slice(5));
  }
  return null;
}

/** The one computer the environment filter still shows, when it is another one and `project` has a session there. */
export function filteredHost(
  hidden: string[],
  sessions: readonly { project: string; command: string[] }[],
  project: string,
): string | null {
  const all = new Set([
    LOCAL_ENVIRONMENT,
    ...sessions.map(({ command }) => environmentOf(command) ?? LOCAL_ENVIRONMENT),
  ]);
  const shown = [...all].filter((environment) => !hidden.includes(environment));
  if (shown.length !== 1) return null;
  return sessions.some((session) => session.project === project && environmentOf(session.command) === shown[0])
    ? shown[0]!
    : null;
}

const groupId = (row: ThreadRow) => (typeof row.info?.sidebar.group === "string" ? row.info.sidebar.group : null);

function snoozeState(row: ThreadRow, now: number): "snoozed" | "woke" | "none" {
  if (row.section !== "snoozed") return "none";
  const sidebar = row.info?.sidebar ?? {};
  const until = sidebar.snoozedUntil === undefined ? Infinity : time(sidebar.snoozedUntil);
  if (until === null || until <= now) return "woke";
  // T3's raised hand: a new request or failure since the snooze wakes it; one from before means "ask me later".
  const at = time(sidebar.snoozedAt);
  // Without a timestamp nothing tells new from old: a legacy snooze, or a row that Agent just snoozed and whose
  // `info`, read apart from it, is still from before.
  const fresh = at !== null && (row.info?.updated ?? 0) > at;
  // Done means unread.
  const asks = row.status === "done" || row.status === "needs_you" || row.status === "failed";
  return asks && fresh ? "woke" : "snoozed";
}

/** A turn sent after the settle reopens it, as T3's server does when a message reaches a settled thread. */
function reopened(row: ThreadRow) {
  if (row.section !== "settled" || !(isRunning(row.status) || row.status === "waiting")) return false;
  const at = time(row.info?.sidebar.settledAt);
  return at !== null && !row.info?.sidebar.settledRunning && (row.info?.updated ?? 0) > at;
}

/** The section T3 lists the thread in: snoozed, then settled, then pinned, then working, else active. */
export function sectionOf(
  row: ThreadRow,
  now: number,
  workingShelf: boolean,
  grouped = (each: ThreadRow) => groupId(each) !== null,
) {
  if (snoozeState(row, now) === "snoozed") return "snoozed" as const;
  if (row.section === "settled" && !reopened(row)) return "settled" as const;
  if (row.section === "pinned") return "pinned" as const;
  // A group stays in place while its members work, so its threads never wait in Working.
  if (workingShelf && !grouped(row) && isWorking(row.status)) return "working" as const;
  return "active" as const;
}

export type PartitionOptions = {
  now: number;
  workingShelf: boolean;
  boring: boolean;
  threadSort: ThreadSort;
  /** The groups that exist; without them any group id keeps a thread in place. */
  groups?: ThreadGroup[];
};

export type Partition = {
  drafts: ThreadRow[];
  pinned: ThreadRow[];
  active: ThreadRow[];
  working: ThreadRow[];
  snoozed: ThreadRow[];
  settled: ThreadRow[];
  archived: ThreadRow[];
  hidden: ThreadRow[];
  /** Snoozes past their time or woken early, and settles a turn reopened: the window stores each. */
  woke: string[];
  /** When the next snooze ends, for the timer that wakes it. */
  nextWakeAt: number | null;
  /** Drafts discarded with an undo still pending or never finished: the window deletes each once its undo is over. */
  discarded: { id: string; at: number }[];
};

const updatedOf = (row: ThreadRow) => row.info?.updated ?? 0;
const createdOf = (row: ThreadRow) => row.info?.created || updatedOf(row);
const placeOf = (row: ThreadRow) => row.info?.order ?? -updatedOf(row);
const byNewest = (a: ThreadRow, b: ThreadRow) => updatedOf(b) - updatedOf(a);
const byPlace = (a: ThreadRow, b: ThreadRow) => placeOf(a) - placeOf(b) || byNewest(a, b);
const wakeOf = (row: ThreadRow) => {
  const until = row.info?.sidebar.snoozedUntil;
  return until === undefined ? Infinity : (time(until) ?? Infinity);
};
const settledAtOf = (row: ThreadRow) => time(row.info?.sidebar.settledAt) ?? updatedOf(row);
const bySettled = (a: ThreadRow, b: ThreadRow) =>
  settledAtOf(b) - settledAtOf(a) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

export function threadOrder(sort: ThreadSort) {
  return sort === "created_at"
    ? (a: ThreadRow, b: ThreadRow) => createdOf(b) - createdOf(a)
    : (a: ThreadRow, b: ThreadRow) => byNewest(a, b);
}

/** T3's `partitionThreadList`, over core's rows. */
export function partition(rows: ThreadRow[], options: PartitionOptions): Partition {
  const known = options.groups && new Set(options.groups.map((group) => group.id));
  const grouped = (row: ThreadRow) => {
    const id = groupId(row);
    return id !== null && (!known || known.has(id));
  };
  const workingShelf = options.workingShelf && !options.boring;
  const parts: Partition = {
    drafts: [],
    pinned: [],
    active: [],
    working: [],
    snoozed: [],
    settled: [],
    archived: [],
    hidden: [],
    woke: [],
    nextWakeAt: null,
    discarded: [],
  };
  for (const row of rows) {
    const discardedAt = time(row.info?.sidebar.discardedAt);
    if (discardedAt !== null) {
      parts.discarded.push({ id: row.id, at: discardedAt });
      continue;
    }
    if (row.archived) {
      parts.archived.push(row);
      continue;
    }
    if (row.draft) {
      parts.drafts.push(row);
      continue;
    }
    if (row.hiddenProject) {
      parts.hidden.push(row);
      continue;
    }
    if (snoozeState(row, options.now) === "woke" || reopened(row)) parts.woke.push(row.id);
    parts[sectionOf(row, options.now, workingShelf, grouped)].push(row);
  }
  // A pinned member takes its whole group to Pinned. The unpinned members follow its pinned ones and hold no place of
  // their own, as in T3: the group stays where its pinned members are.
  parts.pinned.sort(byPlace);
  if (known) {
    const pinnedGroups = new Set(parts.pinned.map(groupId).filter((id): id is string => id !== null && known.has(id)));
    if (pinnedGroups.size) {
      const moved = parts.active.filter((row) => pinnedGroups.has(groupId(row) ?? ""));
      parts.active = parts.active.filter((row) => !moved.includes(row));
      parts.pinned.push(...moved.sort(byPlace));
    }
  }
  if (options.boring) {
    parts.active.sort(threadOrder(options.threadSort));
  } else {
    // What returned from Working or needs the user comes first, newest return on top; the rest keeps its order.
    const attention = parts.active.filter((row) => ATTENTION.includes(row.status)).sort(byNewest);
    const rest = parts.active.filter((row) => !ATTENTION.includes(row.status)).sort(byPlace);
    parts.active = [...attention, ...rest];
  }
  parts.working.sort(byNewest);
  parts.snoozed.sort((a, b) => wakeOf(a) - wakeOf(b) || byNewest(a, b));
  parts.settled.sort(bySettled);
  parts.archived.sort(byNewest);
  parts.drafts.sort(byNewest);
  const next = parts.snoozed.map(wakeOf).find((wake) => Number.isFinite(wake));
  parts.nextWakeAt = next ?? null;
  return parts;
}

/**
 * The wake a thread takes as it joins `group` (BAR-60), as T3's server gives it on `thread.group.set`: when every listed,
 * unsettled member is asleep, a thread that is not archived, pinned, settled or asleep itself sleeps until the latest
 * of them wakes. A join never hides a request or a failure, so a thread that asks for the user or failed joins awake,
 * as does any other: null.
 */
export function joinedWake(row: ThreadRow, members: ThreadRow[], group: string, now: number): string | null {
  if (groupId(row) === group || row.archived || row.draft || row.section === "pinned") return null;
  if ((row.section === "settled" && !reopened(row)) || snoozeState(row, now) === "snoozed") return null;
  if (row.status === "needs_you" || row.status === "failed") return null;
  // Crew members core draws on their parent's rail are not listed on their own, as T3's subagents.
  const listed = members.filter(
    (member) =>
      member.id !== row.id &&
      groupId(member) === group &&
      !member.archived &&
      !member.draft &&
      !member.nested &&
      !(member.section === "settled" && !reopened(member)),
  );
  if (!listed.length || !listed.every((member) => snoozeState(member, now) === "snoozed")) return null;
  const latest = listed.reduce((last, member) => (wakeOf(member) > wakeOf(last) ? member : last));
  return latest.info?.sidebar.snoozedUntil ?? INDEFINITE_SNOOZE_UNTIL;
}

export function hiddenByTags(row: ThreadRow, prefs: SidebarPrefs) {
  if (!prefs.hideTagged) return false;
  const tags = row.info?.sidebar.tags;
  if (!Array.isArray(tags) || !tags.length) return false;
  return !prefs.hiddenTags.length || tags.some((tag) => prefs.hiddenTags.includes(tag));
}

// ---------------------------------------------------------------------------------------------------------------
// The flat list the virtual list draws.

export type ShelfKey = "working" | "snoozed" | "settled" | "hidden" | "archived";

export type Item =
  | { kind: "row"; key: string; row: ThreadRow; section: ListSection; depth: number; group?: string; folder?: string }
  | { kind: "divider"; key: string }
  | {
      kind: "boundary";
      key: string;
      label: string;
      section: "pinned" | "active";
      count: number;
    }
  | {
      kind: "group";
      key: string;
      group: ThreadGroup;
      section: ListSection;
      rows: ThreadRow[];
      collapsed: boolean;
      urgency: Status | null;
    }
  | {
      kind: "folder";
      key: string;
      project: string;
      label: string;
      monogram: string | null;
      pinned: boolean;
      /** A hidden project, listed while hidden projects show. */
      hidden?: boolean;
      collapsed: boolean;
      count: number;
      urgency: Status | null;
    }
  /** A bot that works in the folder's project (`bots-model.ts`); the window draws it. */
  | { kind: "bot"; key: string; bot: string; project: string }
  | { kind: "more"; key: string; target: string; label: string; count: number; less?: boolean }
  | { kind: "spacer"; key: string }
  | { kind: "shelf"; key: string; shelf: ShelfKey; label: string; count: number; expanded: boolean };

/** Display aliases only. Each row keeps its actual project for commands, scope and handoff. */
export function repositoryFolders(
  groups: SidebarGroup[],
  infos: SessionView[],
  hints: ReadonlyMap<string, { key: string; relative: string }> | undefined,
  prefs: SidebarPrefs,
) {
  const aliases = new Map<string, string>();
  if (!hints?.size) return aliases;
  const hosts = new Map(infos.map((info) => [info.id, info.host]));
  const members = new Map<string, Row[]>();
  for (const group of groups) {
    if (group.kind.kind !== "project" || group.kind.hidden) continue;
    for (const row of group.rows) {
      if (row.nested) continue;
      const hint = hints.get(row.id);
      if (!hint) continue;
      const mode = prefs.groupingOverrides[hint.key] ?? prefs.grouping;
      if (mode === "separate") continue;
      const key = JSON.stringify([hint.key, mode === "repository_path" ? hint.relative : ""]);
      const list = members.get(key) ?? [];
      list.push(row);
      members.set(key, list);
    }
  }
  for (const rows of members.values()) {
    const first = rows.find((row) => !hosts.get(row.id)) ?? rows[0];
    if (!first) continue;
    for (const row of rows) if (row.project !== first.project) aliases.set(row.id, first.project);
  }
  return aliases;
}

function groupedProjects(groups: SidebarGroup[], aliases: ReadonlyMap<string, string> | undefined) {
  if (!aliases?.size) return groups;
  const moved = new Map<string, Row[]>();
  const kept = groups.map((group) => {
    if (group.kind.kind !== "project" || group.kind.hidden) return group;
    let target: string | undefined;
    const rows = group.rows.filter((row) => {
      if (!row.nested) target = aliases.get(row.id);
      if (!target) return true;
      const list = moved.get(target) ?? [];
      list.push(row);
      moved.set(target, list);
      return false;
    });
    return { ...group, rows };
  });
  return kept.flatMap((group, i) => {
    if (group.kind.kind !== "project") return [group];
    const rows = [...group.rows, ...(moved.get(group.title) ?? [])];
    return rows.length || !groups[i]?.rows.length ? [{ ...group, rows }] : [];
  });
}

export type FolderInfo = { project: string; label: string; monogram: string | null; pinned: boolean };

export type BuildOptions = PartitionOptions & {
  prefs: SidebarPrefs;
  current: string | undefined;
  dragging?: boolean;
  settledLimit?: number;
  showHidden?: boolean;
  showArchived?: boolean;
  /** Projects core lists, empty ones too, for the boring sidebar's folders. */
  folders?: FolderInfo[];
  aliases?: ReadonlyMap<string, string>;
  /** Folders listing all their rows instead of the first six. */
  showAllFolders?: string[];
};

const URGENCY: Status[] = ["needs_you", "failed", "done", "working", "starting", "waiting"];

/** The most urgent status among `rows`, shown on a folded group or folder in place of its count. */
export function groupUrgency(rows: ThreadRow[]): Status | null {
  let best: number | null = null;
  for (const row of rows) {
    const rank = URGENCY.indexOf(row.status);
    if (rank !== -1 && (best === null || rank < best)) best = rank;
  }
  return best === null ? null : URGENCY[best]!;
}

const SHELF_LABELS: Record<ShelfKey, string> = {
  working: msg("Working"),
  snoozed: msg("Snoozed"),
  settled: msg("Settled"),
  hidden: msg("Hidden projects"),
  archived: msg("Archived"),
};

export function buildItems(parts: Partition, options: BuildOptions): Item[] {
  const { prefs, current } = options;
  const shown = (row: ThreadRow) => !hiddenByTags(row, prefs);
  const groupsById = new Map(prefs.groupsEnabled ? prefs.groups.map((group) => [group.id, group]) : []);
  const items: Item[] = [];
  const pushRow = (
    row: ThreadRow,
    section: ListSection,
    depth = 0,
    extra: { group?: string; folder?: string } = {},
  ) => {
    items.push({ kind: "row", key: `row:${row.id}`, row, section, depth, ...extra });
    for (const child of row.children) pushRow(child, section, depth + 1, extra);
  };
  const pushSection = (rows: ThreadRow[], section: ListSection) => {
    const done = new Set<string>();
    for (const row of rows) {
      const group = groupsById.get(groupId(row) ?? "");
      if (!group) {
        pushRow(row, section);
        continue;
      }
      if (done.has(group.id)) continue;
      done.add(group.id);
      const members = rows.filter((each) => groupId(each) === group.id);
      const key = section === "pinned" || section === "active" ? `group:${group.id}` : `group:${group.id}@${section}`;
      items.push({
        kind: "group",
        key,
        group,
        section,
        rows: members,
        collapsed: group.collapsed,
        urgency: groupUrgency(members),
      });
      for (const member of members) {
        // A folded group keeps the open thread's row, so the user can see where they are.
        if (!group.collapsed || member.id === current) pushRow(member, section, 1, { group: group.id });
      }
    }
  };
  const routeOnly = (rows: ThreadRow[]) => rows.filter((row) => row.id === current);

  const drafts = parts.drafts.filter(shown);
  for (const row of drafts) pushRow(row, "drafts");
  if (drafts.length) items.push({ kind: "divider", key: "divider:drafts" });

  const pinned = parts.pinned.filter(shown);
  const active = parts.active.filter(shown);
  const working = parts.working.filter(shown);
  const snoozed = parts.snoozed.filter(shown);
  const settled = parts.settled.filter(shown);
  const folders = options.boring ? foldersOf(active, options) : null;
  const listed = pinned.length + active.length + working.length + snoozed.length + settled.length;
  if (listed === 0 && !folders?.length) {
    pushExtraShelves(items, parts, options, shown, pushRow);
    return items;
  }

  const shelf = (key: ShelfKey, count: number, expanded: boolean) =>
    items.push({ kind: "shelf", key: `shelf:${key}`, shelf: key, label: SHELF_LABELS[key], count, expanded });
  if (pinned.length || options.dragging)
    items.push({
      kind: "boundary",
      key: "boundary:pinned",
      label: msg("Pinned"),
      section: "pinned",
      count: pinned.length,
    });
  pushSection(pinned, "pinned");
  if (folders) {
    for (const folder of folders) {
      const collapsed = prefs.collapsedFolders.includes(folder.project);
      items.push({
        kind: "folder",
        key: `folder:${folder.project}`,
        project: folder.project,
        label: folder.label,
        monogram: folder.monogram,
        pinned: folder.pinned,
        collapsed,
        count: folder.rows.length,
        urgency: groupUrgency(folder.rows),
      });
      const showAll = !collapsed && !!options.showAllFolders?.includes(folder.project);
      const preview = collapsed ? 0 : FOLDER_PREVIEW_COUNT;
      const head = folder.rows.slice(0, preview);
      const hidden = folder.rows.slice(preview).filter((row) => row.id !== current);
      const rows = showAll || !hidden.length ? folder.rows : [...head, ...routeOnly(folder.rows.slice(preview))];
      for (const row of rows) pushRow(row, "active", 0, { folder: folder.project });
      if (!collapsed && hidden.length && !showAll)
        items.push({
          kind: "more",
          key: `more:${folder.project}`,
          target: folder.project,
          label: `Show ${hidden.length} more`,
          count: hidden.length,
        });
      else if (showAll && hidden.length)
        items.push({
          kind: "more",
          key: `more:${folder.project}`,
          target: folder.project,
          label: "Show less",
          count: 0,
          less: true,
        });
    }
  } else {
    // A group stays whole: one member that needs the user takes it to Needs you.
    const urgentGroups = new Set(active.filter(needsYou).map(groupId));
    const urgent = (row: ThreadRow) => {
      const group = groupId(row);
      return needsYou(row) || (group !== null && groupsById.has(group) && urgentGroups.has(group));
    };
    const needing = active.filter(urgent);
    const calm = active.filter((row) => !urgent(row));
    const grouped = calm.filter((row) => groupsById.has(groupId(row) ?? ""));
    const idle = calm.filter((row) => !grouped.includes(row));
    if (needing.length) {
      items.push({
        kind: "boundary",
        key: "boundary:needs-you",
        label: msg("Needs you"),
        section: "active",
        count: needing.length,
      });
      pushSection(needing, "active");
    }
    if (working.length) {
      shelf("working", working.length, prefs.shelves.working);
      pushSection(prefs.shelves.working ? working : routeOnly(working), "working");
    }
    if (grouped.length) {
      items.push({
        kind: "boundary",
        key: "boundary:groups",
        label: msg("Groups"),
        section: "active",
        count: new Set(grouped.map(groupId)).size,
      });
      pushSection(grouped, "active");
    }
    if (idle.length || options.dragging)
      items.push({
        kind: "boundary",
        key: "boundary:active",
        label: msg("Idle"),
        section: "active",
        count: idle.length,
      });
    pushSection(idle, "active");
  }

  items.push({ kind: "spacer", key: "spacer" });
  if (snoozed.length) {
    shelf("snoozed", snoozed.length, prefs.shelves.snoozed);
    pushSection(prefs.shelves.snoozed ? snoozed : routeOnly(snoozed), "snoozed");
  }
  pushSettledShelf(items, settled, options, (rows) => pushSection(rows, "settled"));
  pushExtraShelves(items, parts, options, shown, pushRow);
  return items;
}

/** Folded or paged, the shelf keeps the open thread's row, so the user can see where they are. */
function pushSettledShelf(
  items: Item[],
  settled: ThreadRow[],
  options: { prefs: SidebarPrefs; current: string | undefined; settledLimit?: number },
  pushRows: (rows: ThreadRow[]) => void,
) {
  const expanded = options.prefs.shelves.settled;
  items.push({
    kind: "shelf",
    key: "shelf:settled",
    shelf: "settled",
    label: SHELF_LABELS.settled,
    count: settled.length,
    expanded,
  });
  const page = expanded ? settled.slice(0, options.settledLimit ?? SETTLED_INITIAL_COUNT) : [];
  const route = settled.find((row) => row.id === options.current && !page.includes(row));
  const paged = route ? [...page, route] : page;
  pushRows(paged);
  const hidden = settled.length - paged.length;
  if (expanded && hidden > 0) {
    const count = Math.min(hidden, SETTLED_PAGE_COUNT);
    items.push({ kind: "more", key: "more:settled", target: "settled", label: `Show ${count} more`, count });
  }
}

/** ADE's own shelves, under Settled: hidden projects and the archive, while their toggles show them. */
function pushExtraShelves(
  items: Item[],
  parts: Partition,
  options: BuildOptions,
  shown: (row: ThreadRow) => boolean,
  pushRow: (row: ThreadRow, section: ListSection) => void,
) {
  for (const [key, rows, on] of [
    ["hidden", parts.hidden, options.showHidden],
    ["archived", parts.archived, options.showArchived],
  ] as const) {
    const listed = rows.filter(shown);
    if (!on || !listed.length) continue;
    if (!items.some((item) => item.kind === "spacer")) items.push({ kind: "spacer", key: "spacer" });
    items.push({
      kind: "shelf",
      key: `shelf:${key}`,
      shelf: key,
      label: SHELF_LABELS[key],
      count: listed.length,
      expanded: true,
    });
    for (const row of listed) pushRow(row, key);
  }
}

function foldersOf(active: ThreadRow[], options: BuildOptions) {
  const { prefs } = options;
  const byProject = new Map<string, FolderInfo & { rows: ThreadRow[] }>();
  for (const folder of options.folders ?? []) {
    // Boring mode keeps a pinned or scoped project's folder, empty or not, so it can start a thread.
    if (folder.pinned || prefs.projectScope.includes(folder.project))
      byProject.set(folder.project, { ...folder, rows: [] });
  }
  for (const row of active) {
    const project = options.aliases?.get(row.id) ?? row.project;
    let folder = byProject.get(project);
    if (!folder) {
      const known = options.folders?.find((each) => each.project === project);
      folder = {
        project: project,
        label: known?.label ?? row.project_label,
        monogram: known?.monogram ?? row.monogram,
        pinned: known?.pinned ?? false,
        rows: [],
      };
      byProject.set(project, folder);
    }
    folder.rows.push(row);
  }
  const folders = [...byProject.values()];
  for (const folder of folders) folder.rows.sort(threadOrder(prefs.threadSort));
  const newest = (folder: { rows: ThreadRow[] }) => Math.max(0, ...folder.rows.map(updatedOf));
  const oldest = (folder: { rows: ThreadRow[] }) => Math.max(0, ...folder.rows.map(createdOf));
  const manual = (folder: { project: string }) => {
    const index = prefs.projectOrder.indexOf(folder.project);
    return index === -1 ? Number.MAX_SAFE_INTEGER : index;
  };
  return folders.sort(
    (a, b) =>
      Number(b.pinned) - Number(a.pinned) ||
      (prefs.projectSort === "manual" ? manual(a) - manual(b) : 0) ||
      (prefs.projectSort === "created_at" ? oldest(b) - oldest(a) : newest(b) - newest(a)) ||
      a.label.localeCompare(b.label),
  );
}

/**
 * ADE's Group by project: core's project groups as folders, each with the rows of its project that are not settled,
 * in core's order (pinned first, then the order a drag gave); drafts on top, the Settled shelf and the archive last.
 * A project's bots come first in its folder; one that has bots and no session has a folder too.
 */
export function buildProjectItems(
  groups: SidebarGroup[],
  infos: SessionView[],
  options: {
    prefs: SidebarPrefs;
    current: string | undefined;
    now: number;
    settledLimit?: number;
    aliases?: ReadonlyMap<string, string>;
    bots?: ReadonlyMap<string, readonly { id: string }[]>;
  },
): Item[] {
  const { prefs, current, now, bots } = options;
  const items: Item[] = [];
  const pushBots = (project: string) => {
    for (const { id } of bots?.get(project) ?? []) items.push({ kind: "bot", key: `bot:${id}`, bot: id, project });
  };
  const botsIn = (project: string) => bots?.get(project)?.length ?? 0;
  const listed = new Set(groups.map((group) => group.title));
  const pushOthers = () => {
    for (const project of bots?.keys() ?? []) {
      if (listed.has(project) || (prefs.projectScope.length > 0 && !prefs.projectScope.includes(project))) continue;
      listed.add(project);
      const label = project.split(/[\\/]/).findLast(Boolean) ?? project;
      const collapsed = prefs.collapsedFolders.includes(project);
      items.push({
        kind: "folder",
        key: `folder:${project}`,
        project,
        label,
        monogram: label.slice(0, 1).toUpperCase(),
        pinned: false,
        collapsed,
        count: botsIn(project),
        urgency: null,
      });
      if (!collapsed) pushBots(project);
    }
  };
  const pushRow = (row: ThreadRow, section: ListSection, depth: number, folder?: string) => {
    items.push({ kind: "row", key: `row:${row.id}`, row, section, depth, ...(folder ? { folder } : {}) });
    for (const child of row.children) pushRow(child, section, depth + 1, folder);
  };
  const sectionFor = (row: ThreadRow): ListSection =>
    row.archived ? "archived" : sectionOf(row, now, false, () => true);
  const settled: ThreadRow[] = [];
  let archive: { rows: ThreadRow[]; count: number } | undefined;
  for (const group of groupedProjects(groups, options.aliases)) {
    const rows: ThreadRow[] = [];
    for (const row of threadRows([group], infos)) {
      // A discarded draft waits out its undo unseen, as in `partition`.
      if (time(row.info?.sidebar.discardedAt) !== null) continue;
      (sectionFor(row) === "settled" ? settled : rows).push(row);
    }
    const kind = group.kind;
    if (kind.kind === "drafts") {
      for (const row of rows) pushRow(row, "drafts", 0);
      if (rows.length) items.push({ kind: "divider", key: "divider:drafts" });
    } else if (kind.kind === "project") {
      const collapsed = prefs.collapsedFolders.includes(group.title);
      const all = rows.flatMap(function flat(row): ThreadRow[] {
        return [row, ...row.children.flatMap(flat)];
      });
      items.push({
        kind: "folder",
        key: `folder:${group.title}`,
        project: group.title,
        label: kind.label,
        monogram: kind.monogram,
        pinned: kind.pinned,
        hidden: kind.hidden,
        collapsed,
        count: all.length + botsIn(group.title),
        urgency: groupUrgency(all),
      });
      if (!collapsed) pushBots(group.title);
      for (const row of rows) {
        if (!collapsed) pushRow(row, sectionFor(row), 0, group.title);
        // A folded folder keeps the open thread's row, so the user can see where they are.
        else if (row.id === current)
          items.push({
            kind: "row",
            key: `row:${row.id}`,
            row,
            section: sectionFor(row),
            depth: 0,
            folder: group.title,
          });
        else {
          const child = all.find((each) => each.id === current && row.children.includes(each));
          if (child)
            items.push({
              kind: "row",
              key: `row:${child.id}`,
              row: child,
              section: sectionFor(child),
              depth: 1,
              folder: group.title,
            });
        }
      }
    } else if (kind.kind === "archived") {
      archive = { rows, count: group.rows.length };
    } else {
      for (const row of rows) pushRow(row, sectionFor(row), 0);
    }
  }
  pushOthers();
  if (settled.length || archive) items.push({ kind: "spacer", key: "spacer" });
  if (settled.length)
    pushSettledShelf(items, settled.sort(bySettled), options, (rows) => {
      for (const row of rows) pushRow(row, "settled", 0);
    });
  if (archive) {
    items.push({
      kind: "shelf",
      key: "shelf:archived",
      shelf: "archived",
      label: SHELF_LABELS.archived,
      count: archive.count,
      expanded: true,
    });
    for (const row of archive.rows) pushRow(row, "archived", 0);
  }
  return items;
}

/** The next item focus moves to with Up (-1) or Down (1): rows and headings, never a divider or the spacer. */
export function moveFocus(items: Item[], index: number, delta: 1 | -1) {
  for (let next = index + delta; next >= 0 && next < items.length; next += delta) {
    if (isFocusable(items[next]!)) return next;
  }
  return index;
}

export const isFocusable = (item: Item) =>
  item.kind !== "spacer" && item.kind !== "divider" && item.kind !== "boundary";

/**
 * Where focus goes after the list changed under the item that had it, as T3's `restoreFocus` (`lib/sidebarTree.ts`)
 * follows a row to another shelf: the same item where it is still listed, else the row it was nested under, else the
 * focusable item now at its place (`place` counts focusable items), the last one past the end; -1 in an empty list
 * (BAR-44).
 */
export function focusAfterChange(items: Item[], key: string, place: number, parent?: string) {
  const same = items.findIndex((item) => item.key === key);
  if (same !== -1) return same;
  const above = parent === undefined ? -1 : items.findIndex((item) => item.key === parent);
  if (above !== -1) return above;
  const order = items.flatMap((item, index) => (isFocusable(item) ? [index] : []));
  return order.length ? order[Math.min(Math.max(place, 0), order.length - 1)]! : -1;
}

/** The key of the row a nested row is listed under (T3's `data-sidebar-parent`), for focus to fall back to. */
export function parentKey(items: Item[], index: number) {
  const item = items[index];
  if (item?.kind !== "row" || item.depth === 0) return undefined;
  for (let at = index - 1; at >= 0; at--) {
    const each = items[at];
    if (each?.kind === "row" && each.depth < item.depth) return each.key;
  }
  return undefined;
}

// ---------------------------------------------------------------------------------------------------------------
// The keys that open the next or previous thread: T3's `thread.next` and `thread.previous`.

export type TraversalDirection = "previous" | "next";

/**
 * The row the open thread stands at (T3's `resolveListedAncestorThreadRef`): its own, else the nearest thread it was
 * started from that the list shows, as a coordinator stands for its folded crew; the thread itself when none is.
 * Null with no thread open.
 */
export function listedAncestor(
  order: readonly string[],
  current: string | undefined,
  parentOf: (id: string) => string | undefined,
): string | null {
  if (current === undefined) return null;
  const seen = new Set<string>();
  for (let id: string | undefined = current; id && !seen.has(id); id = parentOf(id)) {
    if (order.includes(id)) return id;
    seen.add(id);
  }
  return current;
}

/**
 * T3's `resolveAdjacentThreadId`: the thread after `current` in `order`, or before it, round from one end to the
 * other. From a thread `order` leaves out, or none, it is the first, or the last going back; the only listed thread has
 * none, so the key falls through.
 */
export function adjacentThread(
  order: readonly string[],
  current: string | null,
  direction: TraversalDirection,
): string | null {
  const index = current === null ? -1 : order.indexOf(current);
  if (index === -1) return (direction === "previous" ? order.at(-1) : order[0]) ?? null;
  if (order.length === 1) return null;
  const step = direction === "previous" ? -1 : 1;
  return order[(index + step + order.length) % order.length] ?? null;
}

// ---------------------------------------------------------------------------------------------------------------
// Drag and drop.

export type DropIntent =
  /** Above `target`; `ungroup` takes it out of its group, as it lands among the loose rows. */
  | { kind: "reorder"; target: string; section: "pinned" | "active"; ungroup?: true }
  | { kind: "file"; section: "pinned" | "active" | "settled" }
  | { kind: "move"; project: string }
  | { kind: "move-folder"; order: string[] }
  /** Into `group`, above `target` when it lands on an active member. */
  | { kind: "group"; group: string; target?: string }
  | { kind: "ungroup" }
  /** A group's heading dragged: `members`, in their order, above `target`; in Pinned only its pinned members move. */
  | { kind: "move-group"; group: string; target: string; section: "pinned" | "active"; members: string[] };

/**
 * What dropping `dragged`, a row id or a group heading's key, on `target`, a row id or an item key, does; null where it
 * changes nothing.
 */
export function dropIntent(items: Item[], dragged: string, target: string): DropIntent | null {
  const source = items.find((item) => item.kind === "row" && item.row.id === dragged);
  const landing = items.find((item) => item.key === target || item.key === `row:${target}`);
  if (!landing) return null;
  if (dragged.startsWith("folder:")) {
    const folders = items.filter(
      (item): item is Extract<Item, { kind: "folder" }> => item.kind === "folder" && !item.hidden,
    );
    const start = folders.findIndex((item) => item.key === dragged);
    const end = folders.findIndex((item) => item.key === target);
    if (start < 0 || end < 0 || start === end) return null;
    const order = folders.map((item) => item.project);
    if (landing.kind !== "folder" || folders[start].pinned !== landing.pinned) return null;
    order.splice(end, 0, ...order.splice(start, 1));
    return { kind: "move-folder", order };
  }
  if (dragged.startsWith("group:")) return groupDrop(items, dragged, landing);
  const from = source?.kind === "row" ? source : undefined;
  switch (landing.kind) {
    case "row": {
      if (landing.row.id === dragged) return null;
      if (landing.folder && from?.row.project !== landing.row.project)
        return { kind: "move", project: landing.row.project };
      if (landing.group && from?.kind === "row" && from.group !== landing.group)
        return landing.section === "active"
          ? { kind: "group", group: landing.group, target: landing.row.id }
          : { kind: "group", group: landing.group };
      if (landing.section === "pinned" || landing.section === "active") {
        const reorder = { kind: "reorder" as const, target: landing.row.id, section: landing.section };
        if (!from?.group || landing.group === from.group) return reorder;
        // As T3 resolves the drop: right under a row of its own group it stays a member; among loose rows it leaves.
        const above = items
          .slice(0, items.indexOf(landing))
          .filter((item) => !(item.kind === "row" && item.row.id === dragged))
          .at(-1);
        return above?.kind === "row" && above.group === from.group ? reorder : { ...reorder, ungroup: true };
      }
      if (landing.section === "settled")
        return from?.section === "settled" ? null : { kind: "file", section: "settled" };
      return null;
    }
    case "boundary":
      if (landing.key === "boundary:active" && from?.group && from.section === "active") return { kind: "ungroup" };
      return from?.section === landing.section ? null : { kind: "file", section: landing.section };
    case "shelf":
      return landing.shelf === "settled" && from?.section !== "settled" ? { kind: "file", section: "settled" } : null;
    case "folder":
      return from?.row.project === landing.project ? null : { kind: "move", project: landing.project };
    case "group":
      return from?.group === landing.group.id ? null : { kind: "group", group: landing.group.id };
    default:
      return null;
  }
}

/**
 * A group heading's drop (T3's `resolveSidebarDropTarget` for a group): the heading and its members move as one block
 * above the row it lands on, in Pinned or Active and never out of it. On another group it goes above that group's
 * heading, not into it; onto itself, just under its own block or on Active's loose rows, listed apart, nothing moves.
 */
function groupDrop(items: Item[], dragged: string, landing: Item): DropIntent | null {
  const heading = items.find((item) => item.kind === "group" && item.key === dragged);
  if (heading?.kind !== "group" || (heading.section !== "pinned" && heading.section !== "active")) return null;
  const { section } = heading;
  const own = heading.group.id;
  const other = landing.kind === "group" ? landing.group.id : landing.kind === "row" ? landing.group : undefined;
  if (other === own || (other === undefined && section === "active")) return null;
  const target =
    other === undefined
      ? landing
      : items.find((item) => item.kind === "row" && item.group === other && item.section === section);
  if (target?.kind !== "row" || target.section !== section) return null;
  const above = items[items.indexOf(target) - 1];
  if (above?.kind === "row" && above.group === own) return null;
  // The unpinned members of a pinned group follow its pinned ones and hold no place to write.
  const members = heading.rows.filter((row) => section !== "pinned" || row.section === "pinned").map((row) => row.id);
  return { kind: "move-group", group: own, target: target.row.id, section, members };
}

/**
 * The drops, `[member, the row it goes above]`, that put a group's members in their order above `target`. Core files a
 * drop just above its target, so the last goes first and each other member above the one after it.
 */
export function groupMoves(members: readonly string[], target: string): [string, string][] {
  const moves: [string, string][] = [];
  let below = target;
  for (const id of [...members].reverse()) {
    moves.push([id, below]);
    below = id;
  }
  return moves;
}

/** The rows a drag from one row's Settle button to another picks, in list order. */
export function settleRange(order: string[], start: string, end: string) {
  const from = order.indexOf(start);
  const to = order.indexOf(end);
  if (from === -1) return [];
  if (to === -1) return [start];
  return order.slice(Math.min(from, to), Math.max(from, to) + 1);
}

// ---------------------------------------------------------------------------------------------------------------
// Menus.

export type MenuNode = {
  id: string;
  label: string;
  detail?: string;
  disabled?: boolean;
  destructive?: boolean;
  separatorBefore?: boolean;
  checked?: boolean;
  children?: MenuNode[];
};

export type ThreadMenuState = {
  hasProject?: boolean;
  canOperate: boolean;
  /** Settle, snooze and their undo stay available until the host denies the operate scope. */
  canTriage?: boolean;
  isPinned: boolean;
  isSettled: boolean;
  isSnoozed: boolean;
  canSnoozeNow: boolean;
  isRunning: boolean;
  canForceStop?: boolean;
  /** Known false hides the action immediately. Otherwise the open menu verifies the latest run. */
  hasCompletedRun?: boolean;
  isUnread: boolean;
  isArchived: boolean;
  branch: string | null;
  /** Undefined while thread groups are off. */
  grouped: boolean | undefined;
  canMoveWorkspace: boolean;
  canTurnIntoProject: boolean;
  canContinueElsewhere: boolean;
  /** A bot of the window can take the session. */
  canGiveToBot?: boolean;
  canPopout: boolean;
  isPoppedOut?: boolean;
  canOpenInLane: boolean;
  supportsTitleRegeneration: boolean;
  isRegeneratingTitle: boolean;
  confirmsDelete: boolean;
  presets: ResolvedSnoozePreset[];
  /** The shortcut a menu entry runs on the open thread, such as `⌘⇧P` for Pin. */
  shortcutLabel?: (command: string) => string | null;
};

/** Entries whose shortcut runs the same action on the open thread: T3's `THREAD_ACTION_SHORTCUTS`. */
export const THREAD_ACTION_SHORTCUTS: Record<string, string> = {
  popout: "thread.popout",
  settle: "thread.settle",
  unsettle: "thread.settle",
  pin: "thread.pin",
  unpin: "thread.pin",
  "regenerate-title": "thread.regenerateTitle",
};

/** Navigation, read markers and copying stay open to a read-only client; Organize and Hand off are submenus. */
const NEEDS_NO_OPERATE = new Set([
  "find",
  "organize",
  "hand-off",
  "popout",
  "new-thread-on-branch",
  "project-settings",
  "mark-unread",
  "mark-read",
  "share-guest",
  "open-in-lane",
  "copy",
  "copy-path",
  "copy-branch",
  "copy-thread",
  "copy-thread-id",
]);
const TRIAGE = (id: string) =>
  id === "settle" || id === "unsettle" || id === "snooze" || id === "unsnooze" || id.startsWith("snooze:");

function readAction(state: ThreadMenuState | HeaderMenuState): MenuNode[] {
  if (state.isRunning) return [];
  if (state.isUnread) return [{ id: "mark-read", label: "Mark read" }];
  return state.hasCompletedRun === false ? [] : [{ id: "mark-unread", label: "Mark unread" }];
}

export function joinMenuGroups(groups: MenuNode[][]): MenuNode[] {
  return groups
    .filter((group) => group.length > 0)
    .flatMap((group, index) =>
      group.map((item, itemIndex) => (index > 0 && itemIndex === 0 ? { ...item, separatorBefore: true } : item)),
    );
}

function submenuOrSingle(item: MenuNode, children: MenuNode[]): MenuNode[] {
  if (children.length <= 1) return children;
  return [{ ...item, children }];
}

function lockForReadOnly(items: MenuNode[], canTriage: boolean): MenuNode[] {
  return items.map((item) => {
    if (!NEEDS_NO_OPERATE.has(item.id) && !(canTriage && TRIAGE(item.id))) {
      return {
        ...item,
        disabled: true,
        ...(item.children ? { children: item.children.map((child) => ({ ...child, disabled: true })) } : {}),
      };
    }
    if (!item.children) return item;
    const children = lockForReadOnly(item.children, canTriage);
    return children.length && children.every((child) => child.disabled)
      ? { ...item, disabled: true, children }
      : { ...item, children };
  });
}

export function snoozeChildren(presets: ResolvedSnoozePreset[], prefix = "snooze"): MenuNode[] {
  return [
    ...presets.map((preset) => ({ id: `${prefix}:${preset.id}`, label: preset.label, detail: preset.when })),
    { id: `${prefix}:custom`, label: "Custom…", separatorBefore: presets.length > 0 },
  ];
}

function copyChildren(branch: string | null): MenuNode[] {
  return [
    { id: "copy-thread-id", label: "Thread ID" },
    ...(branch ? [{ id: "copy-branch", label: "Branch", separatorBefore: true }] : []),
    { id: "copy-path", label: "Path", separatorBefore: !branch },
  ];
}

function forceStopAction(state: ThreadMenuState | HeaderMenuState): MenuNode[] {
  return state.canOperate && state.canForceStop && state.isRunning && !state.isArchived
    ? [{ id: "force-stop", label: "Force stop agent…", destructive: true }]
    : [];
}

/** The row menu: T3's four groups (status, edit and organize, transfer and copy, remove), with ADE's lane. */
export function threadMenu(state: ThreadMenuState): MenuNode[] {
  const copy: MenuNode[] = [
    { id: "copy-thread", label: "Copy link" },
    { id: "copy", label: "Copy other", children: copyChildren(state.branch) },
  ];
  if (state.isArchived) {
    return joinMenuGroups([
      [{ id: "unarchive", label: "Unarchive" }],
      copy,
      [{ id: "delete", label: state.confirmsDelete ? "Delete…" : "Delete", destructive: true }],
    ]);
  }
  const status: MenuNode[] = [
    state.isPinned ? { id: "unpin", label: "Unpin" } : { id: "pin", label: "Pin" },
    state.isSnoozed
      ? { id: "unsnooze", label: "Wake" }
      : { id: "snooze", label: "Snooze", disabled: !state.canSnoozeNow, children: snoozeChildren(state.presets) },
    state.isSettled ? { id: "unsettle", label: "Un-settle" } : { id: "settle", label: "Settle" },
    ...readAction(state),
    ...forceStopAction(state),
  ];
  const organize: MenuNode[] = [
    ...(state.grouped !== undefined
      ? [
          { id: "group", label: state.grouped ? "Move to group…" : "Add to group…" },
          ...(state.grouped ? [{ id: "ungroup", label: "Remove from group" }] : []),
        ]
      : []),
    ...(state.canMoveWorkspace ? [{ id: "move-workspace", label: "Move to project…", disabled: state.isRunning }] : []),
    ...(state.canTurnIntoProject
      ? [{ id: "turn-into-project", label: "Turn into project", disabled: state.isRunning }]
      : []),
  ];
  const handOff: MenuNode[] = state.canContinueElsewhere
    ? [{ id: "continue-elsewhere", label: "Continue on another machine…" }]
    : [];
  const items = joinMenuGroups([
    status,
    [
      { id: "rename", label: "Rename…", disabled: state.isRegeneratingTitle },
      ...(state.supportsTitleRegeneration
        ? [
            {
              id: "regenerate-title",
              label: state.isRegeneratingTitle ? "Regenerating…" : "Regenerate title",
              disabled: state.isRegeneratingTitle || state.isRunning,
            },
          ]
        : []),
      ...submenuOrSingle({ id: "organize", label: "Organize" }, organize),
      ...(state.hasProject ? [{ id: "project-settings", label: "Project settings" }] : []),
    ],
    [
      ...(state.canPopout
        ? [{ id: "popout", label: state.isPoppedOut ? "Return to main window" : "Pop out into window" }]
        : []),
      ...(state.canGiveToBot ? [{ id: "give-to-bot", label: "Give to a bot…" }] : []),
      ...submenuOrSingle({ id: "hand-off", label: "Hand off" }, handOff),
      ...(state.canOpenInLane ? [{ id: "open-in-lane", label: "Open in new lane" }] : []),
      ...copy,
    ],
    [
      { id: "archive", label: "Archive|button", disabled: state.isRunning },
      { id: "delete", label: state.confirmsDelete ? "Delete…" : "Delete", destructive: true },
    ],
  ]);
  const shown = withShortcuts(items, state.shortcutLabel);
  return state.canOperate ? shown : lockForReadOnly(shown, state.canTriage === true);
}

function withShortcuts(items: MenuNode[], shortcutLabel: ((command: string) => string | null) | undefined) {
  if (!shortcutLabel) return items;
  return items.map((item) => {
    const command = THREAD_ACTION_SHORTCUTS[item.id];
    const detail = command ? shortcutLabel(command) : null;
    return detail ? { ...item, detail } : item;
  });
}

export type HeaderMenuState = {
  canOperate: boolean;
  /** Settle, snooze and their undo stay available until the host denies the operate scope. */
  canTriage?: boolean;
  canFind: boolean;
  canPopout: boolean;
  isPoppedOut?: boolean;
  /** False where the header has no title editor. */
  canRename: boolean;
  /** The groups the thread can join; undefined while thread groups are off. */
  groups: { id: string; name: string }[] | undefined;
  grouped: boolean;
  branch: string | null;
  worktree?: boolean;
  isPinned: boolean;
  isSettled: boolean;
  /** The thread follows the auto-settle setting; false once its menu said Never. */
  autoSettleEnabled: boolean;
  isSnoozed: boolean;
  canSnoozeNow: boolean;
  isRunning: boolean;
  canForceStop?: boolean;
  /** Known false hides the action immediately. Otherwise the open menu verifies the latest run. */
  hasCompletedRun?: boolean;
  isUnread: boolean;
  isArchived: boolean;
  supportsTitleRegeneration: boolean;
  isRegeneratingTitle: boolean;
  canMoveWorkspace: boolean;
  canContinueElsewhere: boolean;
  canGiveToBot?: boolean;
  canTurnIntoProject: boolean;
  hasProject: boolean;
  presets: ResolvedSnoozePreset[];
  /** The key a menu entry runs on the open thread, such as `⌘⇧P` for Pin. */
  shortcutLabel?: (command: string) => string | null;
};

/** T3's `buildGroupMenuItems`: the groups to join and New group…, or the group dialog when there are none. */
function groupEntries(grouped: boolean, groups: { id: string; name: string }[]): MenuNode[] {
  return [
    groups.length === 0
      ? { id: "group", label: grouped ? "Move to group…" : "Add to group…" }
      : {
          id: "groups",
          label: grouped ? "Move to group" : "Add to group",
          children: [
            ...groups.map((group) => ({ id: `group:${group.id}`, label: group.name })),
            { id: "group", label: "New group…", separatorBefore: true },
          ],
        },
    ...(grouped ? [{ id: "ungroup", label: "Remove from group" }] : []),
  ];
}

/**
 * The open thread's title menu: T3's `buildThreadActionMenuItems`, which `chat/ChatHeader.tsx` opens under the title
 * and at the pointer on the header. Find, New thread on the branch, the groups and Auto-settle are its own; T3 has no
 * fork or side chat here, ADE no guest links (T3 Connect), and an archived thread offers
 * Unarchive in Archive's place.
 */
export function headerMenu(state: HeaderMenuState): MenuNode[] {
  const items: MenuNode[] = [
    // The way back leads a popped-out thread's menu.
    ...(state.canPopout && state.isPoppedOut ? [{ id: "popout", label: "Return to main window" }] : []),
    ...(state.canFind ? [{ id: "find", label: "Find in thread" }] : []),
    ...(state.canPopout && !state.isPoppedOut ? [{ id: "popout", label: "Pop out into window" }] : []),
    ...(state.branch || state.worktree
      ? [
          {
            id: "new-thread-on-branch",
            label: state.branch
              ? translate("New thread on {branch}", { branch: state.branch })
              : msg("New thread in this worktree"),
          },
        ]
      : []),
    state.isPinned ? { id: "unpin", label: "Unpin thread" } : { id: "pin", label: "Pin thread" },
    state.isSettled ? { id: "unsettle", label: "Un-settle thread" } : { id: "settle", label: "Settle thread" },
    state.isSnoozed
      ? { id: "unsnooze", label: "Wake thread" }
      : { id: "snooze", label: "Snooze", disabled: !state.canSnoozeNow, children: snoozeChildren(state.presets) },
    ...(state.groups ? groupEntries(state.grouped, state.groups) : []),
    {
      id: "rename",
      label: "Rename thread",
      disabled: !state.canRename || state.isRegeneratingTitle,
      separatorBefore: true,
    },
    ...(state.supportsTitleRegeneration
      ? [
          {
            id: "regenerate-title",
            label: state.isRegeneratingTitle ? "Regenerating…" : "Regenerate title",
            disabled: state.isRegeneratingTitle || state.isRunning,
          },
        ]
      : []),
    ...readAction(state),
    ...forceStopAction(state),
    ...(state.canMoveWorkspace ? [{ id: "move-workspace", label: "Move to project…", disabled: state.isRunning }] : []),
    ...(state.canContinueElsewhere ? [{ id: "continue-elsewhere", label: "Continue on another machine…" }] : []),
    ...(state.canGiveToBot ? [{ id: "give-to-bot", label: "Give to a bot…" }] : []),
    ...(state.canTurnIntoProject
      ? [{ id: "turn-into-project", label: "Turn into project", disabled: state.isRunning }]
      : []),
    {
      id: "auto-settle",
      label: "Auto-settle behavior",
      children: [
        { id: "auto-settle:enabled", label: "Follow settings", checked: state.autoSettleEnabled },
        { id: "auto-settle:disabled", label: "Never", checked: !state.autoSettleEnabled },
      ],
    },
    { id: "copy-thread", label: "Copy link", separatorBefore: true },
    { id: "copy", label: "Copy other", children: copyChildren(state.branch) },
    ...(state.hasProject ? [{ id: "project-settings", label: "Project settings" }] : []),
    state.isArchived
      ? { id: "unarchive", label: "Unarchive", separatorBefore: true }
      : { id: "archive", label: "Archive thread", disabled: state.isRunning, separatorBefore: true },
    { id: "delete", label: "Delete", destructive: true },
  ];
  const shown = withShortcuts(items, state.shortcutLabel);
  return state.canOperate ? shown : lockForReadOnly(shown, state.canTriage === true);
}

/** What the thread menus' entries do: `ids` are the threads an entry acts on, `row` the one its menu belongs to. */
export type ThreadActions = {
  pin: (ids: string[]) => void;
  unpin: (ids: string[]) => void;
  settle: (ids: string[]) => void;
  unsettle: (ids: string[]) => void;
  /** A snooze preset by its id, read again as the entry runs. */
  snooze: (ids: string[], preset: string) => void;
  customSnooze: (ids: string[]) => void;
  wake: (ids: string[]) => void;
  dismissWoke: (ids: string[]) => void;
  markRead: (ids: string[], unread: boolean) => void;
  rename: (row: ThreadRow) => void;
  regenerateTitle: (row: ThreadRow) => void;
  forceStop?: (row: ThreadRow, shownTurn?: string) => void;
  /** Title menu only. */
  find?: (row: ThreadRow) => void;
  /** Title menu only. */
  newThreadOnBranch?: (row: ThreadRow) => void;
  /** The group dialog. */
  group: (ids: string[]) => void;
  joinGroup: (ids: string[], group: string) => void;
  ungroup: (ids: string[]) => void;
  autoSettle: (ids: string[], enabled: boolean) => void;
  moveWorkspace: (row: ThreadRow) => void;
  turnIntoProject: (row: ThreadRow) => void;
  handOff: (row: ThreadRow) => void;
  giveToBot?: (row: ThreadRow) => void;
  popOut: (row: ThreadRow) => void;
  openInLane: (row: ThreadRow) => void;
  copy: (text: string) => void;
  link: (id: string) => string;
  branchOf: (id: string) => string | null;
  archive: (ids: string[]) => void;
  unarchive: (ids: string[]) => void;
  remove: (ids: string[]) => void;
  discard: (row: ThreadRow) => void;
  projectSettings: (row: ThreadRow) => void;
};

/** Runs a thread menu's entry, from the row, draft, snooze or title menu; an id it does not know does nothing. */
export function runThreadAction(choice: string, ids: string[], row: ThreadRow, on: ThreadActions): void {
  switch (choice) {
    case "pin":
      return on.pin(ids);
    case "unpin":
      return on.unpin(ids);
    case "settle":
      return on.settle(ids);
    case "unsettle":
      return on.unsettle(ids);
    case "snooze:custom":
      return on.customSnooze(ids);
    case "unsnooze":
      return on.wake(ids);
    case "dismiss-woke":
      return on.dismissWoke(ids);
    case "mark-read":
      return on.markRead(ids, false);
    case "mark-unread":
      return on.markRead(ids, true);
    case "rename":
      return on.rename(row);
    case "force-stop":
      return on.forceStop?.(row);
    case "regenerate-title":
      return on.regenerateTitle(row);
    case "find":
      return on.find?.(row);
    case "new-thread-on-branch":
      return on.newThreadOnBranch?.(row);
    case "group":
      return on.group(ids);
    case "ungroup":
      return on.ungroup(ids);
    case "auto-settle:enabled":
    case "auto-settle:disabled":
      return on.autoSettle(ids, choice === "auto-settle:enabled");
    case "move-workspace":
      return on.moveWorkspace(row);
    case "turn-into-project":
      return on.turnIntoProject(row);
    case "continue-elsewhere":
      return on.handOff(row);
    case "give-to-bot":
      return on.giveToBot?.(row);
    case "popout":
      return on.popOut(row);
    case "open-in-lane":
      return on.openInLane(row);
    case "copy-thread":
      return on.copy(on.link(row.id));
    case "copy-thread-id":
      return on.copy(row.id);
    case "copy-branch": {
      const branch = on.branchOf(row.id);
      return branch ? on.copy(branch) : undefined;
    }
    case "copy-path":
      return on.copy(row.cwd);
    case "archive":
      return on.archive(ids);
    case "unarchive":
      return on.unarchive(ids);
    case "delete":
      return on.remove(ids);
    case "discard":
      return on.discard(row);
    case "project-settings":
      return on.projectSettings(row);
  }
  if (choice.startsWith("snooze:")) return on.snooze(ids, choice.slice("snooze:".length));
  if (choice.startsWith("group:")) return on.joinGroup(ids, choice.slice("group:".length));
}

/** A draft's menu: T3's `buildDraftActionMenuItems`. */
export function draftMenu(options: { hasPath: boolean; hasBranch: boolean; hasProject: boolean }): MenuNode[] {
  return [
    {
      id: "copy",
      label: "Copy",
      disabled: !options.hasPath && !options.hasBranch,
      children: [
        ...(options.hasPath ? [{ id: "copy-path", label: "Path" }] : []),
        ...(options.hasBranch ? [{ id: "copy-branch", label: "Branch" }] : []),
      ],
    },
    ...(options.hasProject ? [{ id: "project-settings", label: "Project settings" }] : []),
    { id: "discard", label: "Discard draft", destructive: true, separatorBefore: true },
  ];
}

/** A project heading's menu: ADE's new session, worktree and hiding beside T3's copy, pin and settings. */
export function projectMenu(options: {
  pinned: boolean;
  hidden: boolean;
  hasSettings: boolean;
  bots?: boolean;
}): MenuNode[] {
  return [
    { id: "new-session", label: "New thread" },
    { id: "new-worktree-session", label: "New thread in a worktree" },
    ...(options.bots ? [{ id: "new-bot", label: msg("New bot…") }] : []),
    { id: "copy-path", label: "Copy path" },
    options.pinned ? { id: "unpin-project", label: "Unpin project" } : { id: "pin-project", label: "Pin project" },
    ...(options.hasSettings ? [{ id: "project-settings", label: "Project settings" }] : []),
    { id: "sleep-project", label: msg("Sleep project") },
    options.hidden
      ? { id: "show-project", label: msg("Show project") }
      : { id: "hide-project", label: msg("Hide project") },
    { id: "remove-project", label: msg("Remove project"), destructive: true, separatorBefore: true },
  ];
}

/** A thread group's menu, as T3's `SidebarThreadGroup`. */
export function groupMenu(state: {
  section: ListSection;
  settled: boolean;
  snoozed: boolean;
  canEdit: boolean;
  destinations: { project: string; label: string }[];
  presets: ResolvedSnoozePreset[];
}): MenuNode[] {
  const newThread: MenuNode =
    state.destinations.length > 1
      ? {
          id: "group-new",
          label: msg("New thread in group"),
          children: state.destinations.map((destination) => ({
            id: `group-new:${destination.project}`,
            label: destination.label,
          })),
        }
      : { id: "group-new", label: "New thread in group", disabled: state.destinations.length === 0 };
  const pinnable = state.section === "pinned" || state.section === "active";
  return joinMenuGroups([
    [newThread],
    [
      ...(pinnable
        ? [
            state.section === "pinned"
              ? { id: "group-unpin", label: msg("Unpin group") }
              : { id: "group-pin", label: msg("Pin group") },
          ]
        : []),
      state.settled
        ? { id: "group-unsettle", label: msg("Reopen group") }
        : { id: "group-settle", label: msg("Settle group") },
      state.snoozed
        ? { id: "group-wake", label: msg("Wake group") }
        : { id: "group-snooze", label: msg("Snooze group"), children: snoozeChildren(state.presets, "group-snooze") },
    ],
    [
      { id: "group-edit", label: msg("Edit group"), disabled: !state.canEdit },
      { id: "group-dissolve", label: msg("Ungroup threads"), disabled: !state.canEdit },
    ],
  ]);
}

// ---------------------------------------------------------------------------------------------------------------
// Filters, navigation and saved views.

export const NAV_ENTRIES: NavEntry[] = ["pullRequests", "issues", "usage"];
export const NAV_LABELS: Record<NavEntry | "settings", string> = {
  settings: "Settings",
  pullRequests: "Pull requests",
  issues: "Issues",
  usage: "Usage",
};

/** Shift-click reuses the current project. With no projects, New thread starts in Scratch. */
export function newThreadIntent(current: string | undefined, projects: number, here = false): "here" | "choose" {
  return projects > 0 && (!current || (projects > 1 && !here)) ? "choose" : "here";
}

/** The footer's entries: Settings always, then the optional ones the device keeps. */
export function navigationEntries(prefs: SidebarPrefs): (NavEntry | "settings")[] {
  return ["settings", ...NAV_ENTRIES.filter((entry) => !prefs.hiddenNavigation.includes(entry))];
}

export const STATUS_CHIPS = ["Needs you", "Working", "Waiting", "Done", "Failed", "Idle"];

export type SavedFilter = { status?: string | null; agent?: string | null; project?: string | null };

/** A saved view's filters, without one whose value no longer exists, and the message that says so. */
export function applySavedView(filter: SavedFilter, available: { agents: string[]; projects: string[] }) {
  const out = { status: filter.status ?? null, agent: filter.agent ?? null, project: filter.project ?? null };
  const missing: string[] = [];
  if (out.status && !STATUS_CHIPS.includes(out.status)) {
    out.status = null;
    missing.push("status");
  }
  if (out.agent && !available.agents.includes(out.agent)) {
    out.agent = null;
    missing.push("agent");
  }
  if (out.project && !available.projects.includes(out.project)) {
    out.project = null;
    missing.push("project");
  }
  const message = !missing.length
    ? null
    : missing.length === 1
      ? `The view's ${missing[0]} filter is no longer available, so the view loaded without it.`
      : `The view's ${missing.slice(0, -1).join(", ")} and ${missing.at(-1)} filters are no longer available, so the view loaded without them.`;
  return { filter: out, message };
}

export const environmentOfRow = (row: ThreadRow) => row.info?.host ?? LOCAL_ENVIRONMENT;

/** The rows the project scope and the environment filter let through. */
export function scopeRows(rows: ThreadRow[], prefs: SidebarPrefs) {
  return rows.filter(
    (row) =>
      (!prefs.projectScope.length || prefs.projectScope.includes(row.project)) &&
      !prefs.hiddenEnvironments.includes(environmentOfRow(row)),
  );
}

/** The space whose projects are exactly the scope, in any order. */
export function activeSpace(spaces: Space[], scope: string[]) {
  return spaces.find(
    ({ projects }) => projects.length === scope.length && projects.every((project) => scope.includes(project)),
  );
}

/** Saves the scope under `name`. A name in use, in any case, keeps its place and takes the new projects. */
export function saveSpace(spaces: Space[], name: string, projects: string[]): Space[] {
  const space = { name: name.trim(), projects };
  if (!space.name || !projects.length) return spaces;
  const same = (each: Space) => each.name.toLowerCase() === space.name.toLowerCase();
  return spaces.some(same) ? spaces.map((each) => (same(each) ? space : each)) : [...spaces, space];
}

/**
 * Shows or hides machine `environment`. Hiding the last shown machine of every scoped project switches to All projects
 * and remembers the scope; showing one of its machines again brings the scope back.
 */
export function toggleEnvironment(
  prefs: SidebarPrefs,
  environment: string,
  shown: boolean,
  machines: Record<string, string[]>,
): SidebarPrefs {
  const hidden = shown
    ? prefs.hiddenEnvironments.filter((each) => each !== environment)
    : [...new Set([...prefs.hiddenEnvironments, environment])];
  const visible = (project: string) =>
    (machines[project] ?? [LOCAL_ENVIRONMENT]).some((machine) => !hidden.includes(machine));
  if (!shown && prefs.projectScope.length && !prefs.projectScope.some(visible))
    return { ...prefs, hiddenEnvironments: hidden, projectScope: [], rememberedScope: prefs.projectScope };
  if (shown && prefs.rememberedScope.length && prefs.rememberedScope.some(visible))
    return { ...prefs, hiddenEnvironments: hidden, projectScope: prefs.rememberedScope, rememberedScope: [] };
  return { ...prefs, hiddenEnvironments: hidden };
}

// ---------------------------------------------------------------------------------------------------------------
// Auto-settle, undo and project identity.

/** Both automatic rules leave the same threads alone, including those waiting for input. */
export function mayAutoSettle(row: ThreadRow) {
  return (
    !row.archived &&
    !row.draft &&
    row.section === "active" &&
    !isRunning(row.status) &&
    row.status !== "waiting" &&
    row.info !== undefined &&
    row.info.sidebar.autoSettle !== "never"
  );
}

export type LinkedPulls = Pick<ThreadRow, "id" | "cwd" | "project" | "version"> & { numbers: number[] };

/** A new turn, a move or a changed link invalidates the read. A remote checkout is never opened on this computer. */
export function pullsToCheck(rows: ThreadRow[], current?: string): LinkedPulls[] {
  return rows.flatMap((row) => {
    if (!mayAutoSettle(row) || !row.info || row.info.host !== null || row.id === current) return [];
    const numbers = row.info.links.flatMap(([kind, number]) => (kind === "pr" ? [number] : []));
    const { id, cwd, project, version } = row;
    return numbers.length ? [{ id, cwd, project, version, numbers }] : [];
  });
}

/** Count inactivity from the first run on this device so an upgrade does not settle old threads immediately.
 * The merge rule runs independently of the inactivity timer. */
export function autoSettleCandidates(
  rows: ThreadRow[],
  prefs: SidebarPrefs,
  now: number,
  since = 0,
  closed: readonly string[] = [],
) {
  const cutoff = prefs.autoSettleAfterDays === null ? 0 : now - prefs.autoSettleAfterDays * DAY_MS;
  return rows
    .filter((row) => {
      if (!mayAutoSettle(row) || !row.info) return false;
      const linked = row.info.links.some(([kind]) => kind === "pr");
      if (linked && prefs.autoSettleOnMerge && closed.includes(row.id)) return true;
      return (
        row.info.updated > 0 &&
        Math.max(row.info.updated, since) < cutoff &&
        !(prefs.autoSettleKeepPullRequests && linked)
      );
    })
    .map((row) => row.id);
}

export type UndoAction =
  | "Pinned"
  | "Marked read"
  | "Settled"
  | "Snoozed"
  | "Unpinned"
  | "Archived"
  | "Unarchived"
  | "Discarded";

/** The undo notice's short text: "Settled," or "Settled 3,", beside the Undo button. */
export function undoSummary(action: UndoAction, count: number) {
  return translate(count === 1 ? "{action}," : "{action} {count},", { action: translate(UNDO_LABELS[action]), count });
}

/** The whole of it, for the notice's tooltip. */
export function undoMessage(action: UndoAction, count: number) {
  return translate(count === 1 ? "{action} 1 thread." : "{action} {count} threads.", {
    action: translate(UNDO_LABELS[action]),
    count,
  });
}

const UNDO_LABELS: Record<UndoAction, string> = {
  Pinned: msg("Pinned"),
  "Marked read": msg("Marked read"),
  Settled: msg("Settled"),
  Snoozed: msg("Snoozed"),
  Unpinned: msg("Unpinned"),
  Archived: msg("Archived"),
  Unarchived: msg("Unarchived"),
  Discarded: msg("Discarded"),
};

const SINGLE_GLYPH = /^[\p{scx=Han}\p{scx=Hiragana}\p{scx=Katakana}\p{scx=Hangul}]/u;
const WORD = /[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu;

/** T3's monogram: two initials, a digit from the first word when it has one, or one CJK or Hangul glyph. */
export function projectMonogram(name: string): string {
  const words = name.normalize("NFKC").trim().match(WORD) ?? [];
  const first = words[0];
  if (!first) return "PR";
  const glyphs = [...first];
  const initial = glyphs[0]!;
  if (SINGLE_GLYPH.test(initial)) return initial;
  const second =
    glyphs.slice(1).find((glyph) => /\p{N}/u.test(glyph)) ??
    (words.length > 1 ? [...words.at(-1)!][0] : glyphs.at(-1)) ??
    initial;
  return `${[...initial.toUpperCase()][0]}${[...second.toUpperCase()][0]}`;
}

/** T3 Code's project icon colours in its order (`apps/web/src/projectIconColors.ts`): the name's hash picks one. */
export const PROJECT_COLORS = [
  "gray",
  "red",
  "orange",
  "amber",
  "yellow",
  "lime",
  "green",
  "emerald",
  "teal",
  "cyan",
  "sky",
  "blue",
  "indigo",
  "violet",
  "purple",
  "fuchsia",
  "pink",
  "rose",
] as const;
export type ProjectColor = (typeof PROJECT_COLORS)[number];

/** The colour of a project's monogram, as T3's `projectIdentity.ts` hashes the name. */
export function projectColor(name: string): ProjectColor {
  const seed = name.normalize("NFKC").trim().toLocaleLowerCase("en-US") || "project";
  let index = 0;
  for (const glyph of seed) index = (index * 31 + (glyph.codePointAt(0) ?? 0)) % PROJECT_COLORS.length;
  return PROJECT_COLORS[index] ?? "blue";
}
