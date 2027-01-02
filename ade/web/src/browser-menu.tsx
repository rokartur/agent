// The browser tab's ⋮ menu. Its entries, their names and their order are T3 Code's,
// apps/web/src/components/preview/PreviewMoreMenu.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc; the last group is
// this app's own: the recent pages it keeps and the way back to the start page.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuItem,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuShortcut,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@rokartur/ui/menu";
import type { BrowserAppearance } from "./browser-ipc";
import { zoomLabel } from "./browser-keys";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

export const APPEARANCES: readonly { value: BrowserAppearance; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

export type BrowserMenuEntry =
  | { kind: "item"; id: BrowserMenuAction; label: string; disabled: boolean; shortcut?: string }
  | { kind: "appearance"; label: string; disabled: boolean }
  | { kind: "zoom"; label: string; disabled: boolean }
  | { kind: "label"; label: string }
  | { kind: "separator" };

export type BrowserMenuAction =
  | "find"
  | "record"
  | "hardReload"
  | "devTools"
  | "deviceToolbar"
  | "clearCookies"
  | "clearCache"
  | "clearHistory"
  | "startPage";

/** The menu from top to bottom, for a tab in the state given. */
export function browserMenuEntries(tab: {
  /** The tab has a page. Without one only the recent pages can be cleared. */
  opened: boolean;
  /** This build can open DevTools for the page; the entry is left out when it cannot, as T3 Code leaves it out. */
  devTools: boolean;
  deviceToolbar: boolean;
  /** The name of the profile the page's cookies and cache belong to. */
  profile?: string;
  /** An agent opened the tab, which has no start page to go back to. */
  agent?: boolean;
  mac: boolean;
}): BrowserMenuEntry[] {
  const disabled = !tab.opened;
  const item = (id: BrowserMenuAction, label: string, off = disabled): BrowserMenuEntry => ({
    kind: "item",
    id,
    label,
    disabled: off,
  });
  return [
    { ...item("find", "Find on page"), shortcut: tab.mac ? "⌘F" : "Ctrl+F" } as BrowserMenuEntry,
    item("hardReload", "Hard reload"),
    ...(tab.devTools ? [item("devTools", "Toggle DevTools")] : []),
    item("deviceToolbar", tab.deviceToolbar ? "Hide device toolbar" : "Show device toolbar"),
    { kind: "appearance", label: "Appearance", disabled },
    { kind: "separator" },
    { kind: "zoom", label: "Zoom", disabled },
    { kind: "separator" },
    ...(tab.profile ? [{ kind: "label", label: tab.profile } as const] : []),
    item("clearCookies", "Clear cookies"),
    item("clearCache", "Clear cache"),
    { kind: "separator" },
    item("record", "Record tab…"),
    item("clearHistory", "Clear history", false),
    ...(tab.agent ? [] : [item("startPage", "Start page")]),
  ];
}

const ZOOM_BUTTON =
  "flex size-6 items-center justify-center rounded-md border border-border-subtle text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-40";

export function BrowserMenu({
  entries,
  zoom,
  appearance,
  onAction,
  onAppearance,
  onZoom,
}: {
  entries: BrowserMenuEntry[];
  zoom: number;
  appearance: BrowserAppearance;
  onAction: (action: BrowserMenuAction) => void;
  onAppearance: (appearance: BrowserAppearance) => void;
  /** One level in, one out, or back to 100% for 0. */
  onZoom: (step: 1 | -1 | 0) => void;
}) {
  const t = useTranslation();
  return (
    <Menu>
      <MenuTrigger
        aria-label={t("More browser actions")}
        title={t("More")}
        className="flex size-6 flex-none items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground aria-expanded:bg-surface-muted"
      >
        <Icon name="ellipsis-vertical" className="size-3.5" />
      </MenuTrigger>
      <MenuContent align="end">
        {entries.map((entry, index) => {
          const key = `${entry.kind}-${index}`;
          switch (entry.kind) {
            case "separator":
              return <MenuSeparator key={key} />;
            case "label":
              return (
                <MenuGroup key={key}>
                  <MenuLabel className="max-w-64 truncate">{t("Profile: {name}", { name: entry.label })}</MenuLabel>
                </MenuGroup>
              );
            case "appearance":
              return (
                <MenuSub key={key}>
                  <MenuSubTrigger disabled={entry.disabled}>{t(entry.label)}</MenuSubTrigger>
                  <MenuSubContent>
                    <MenuRadioGroup
                      value={appearance}
                      onValueChange={(value: string) => {
                        const next = APPEARANCES.find((candidate) => candidate.value === value);
                        if (next) onAppearance(next.value);
                      }}
                    >
                      {APPEARANCES.map((choice) => (
                        <MenuRadioItem key={choice.value} value={choice.value} closeOnSelect>
                          {t(choice.label)}
                        </MenuRadioItem>
                      ))}
                    </MenuRadioGroup>
                  </MenuSubContent>
                </MenuSub>
              );
            case "zoom":
              return (
                // The row stays open while its buttons step the zoom; choosing the row itself does nothing.
                <MenuItem
                  key={key}
                  value="zoom"
                  label={t(entry.label)}
                  disabled={entry.disabled}
                  closeOnSelect={false}
                  className="justify-between"
                >
                  <span>{t(entry.label)}</span>
                  <span className="flex items-center gap-1">
                    <button
                      type="button"
                      aria-label={t("Zoom out")}
                      disabled={entry.disabled}
                      onClick={() => onZoom(-1)}
                      className={ZOOM_BUTTON}
                    >
                      <Icon name="minus" className="size-3.5" />
                    </button>
                    <span className="min-w-12 text-center text-xs text-muted tabular-nums">{zoomLabel(zoom)}</span>
                    <button
                      type="button"
                      aria-label={t("Zoom in")}
                      disabled={entry.disabled}
                      onClick={() => onZoom(1)}
                      className={ZOOM_BUTTON}
                    >
                      <Icon name="plus" className="size-3.5" />
                    </button>
                    <button
                      type="button"
                      aria-label={t("Reset zoom")}
                      disabled={entry.disabled}
                      onClick={() => onZoom(0)}
                      className={ZOOM_BUTTON.replace("border border-border-subtle ", "")}
                    >
                      <Icon name="rotate-cw" className="size-3.5 -scale-x-100" />
                    </button>
                  </span>
                </MenuItem>
              );
            case "item":
              return (
                <MenuItem
                  key={key}
                  value={entry.id}
                  label={t(entry.label)}
                  disabled={entry.disabled}
                  onSelect={() => onAction(entry.id)}
                >
                  {t(entry.label)}
                  {entry.shortcut && <MenuShortcut aria-hidden>{entry.shortcut}</MenuShortcut>}
                </MenuItem>
              );
          }
        })}
      </MenuContent>
    </Menu>
  );
}
