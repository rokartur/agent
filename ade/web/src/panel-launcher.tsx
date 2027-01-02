// What the right panel can open: the menu of its plus and what it shows without a tab, after T3 Code's `RightPanelTabs`
// (MIT, public/licenses/t3-code-MIT.txt).
import { cn } from "cn";
import { Kbd } from "@rokartur/ui/kbd";
import { RowLight } from "@rokartur/ui/row-light";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuShortcut,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { useEffect, useEffectEvent, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import type { IconName } from "../icons";
import { isBuiltInProfile } from "./browser-prefs";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { choicesOf, letterItem, nextChoice, type PanelItem } from "./panel-items";
import { useKeys } from "./keys";
import { titled } from "./key-title";
import { Tip } from "./tooltip";
import "./panel.css";

export type LaunchItem = PanelItem & { icon: IconName };
type Profile = { id: string; name: string };
type Props = { items: LaunchItem[]; profiles: readonly Profile[]; openProfile: (id: string) => void };

function ProfileRows({ profiles, openProfile }: Pick<Props, "profiles" | "openProfile">) {
  const t = useTranslation();
  return profiles.map((profile) => (
    <MenuItem key={profile.id} className="min-h-7" onSelect={() => openProfile(profile.id)}>
      <span className="truncate">{isBuiltInProfile(profile.id) ? t(profile.name) : profile.name}</span>
    </MenuItem>
  ));
}

export function PanelMenu({
  items,
  profiles,
  openProfile,
  open,
  onOpenChange,
}: Props & { open: boolean; onOpenChange: (open: boolean) => void }) {
  const t = useTranslation();
  const label = t("Add panel surface");
  const choose = (item: LaunchItem) => {
    onOpenChange(false);
    item.onSelect();
  };
  const byLetter = (event: KeyboardEvent) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const item = letterItem(items, event.key);
    if (!item) return;
    // The menu would look for a row that starts with the letter.
    event.preventDefault();
    event.stopPropagation();
    choose(item);
  };
  const row = (item: LaunchItem) => (
    <>
      <Icon name={item.icon} className="size-4 text-muted opacity-80" />
      {t(item.label)}
    </>
  );
  return (
    <Menu open={open} onOpenChange={onOpenChange}>
      <MenuTrigger
        aria-label={label}
        title={titled(label, useKeys().get("ade::NewPanelTab"))}
        className="panel-button text-muted"
      >
        <Icon name="plus" className="size-3.5" />
      </MenuTrigger>
      <MenuContent className="min-w-40" onKeyDownCapture={byLetter}>
        {items.map((item) => {
          if (item.key === "B")
            return (
              <MenuSub key={item.key}>
                <MenuSubTrigger className="min-h-7" onClick={() => choose(item)}>
                  {row(item)}
                  <MenuShortcut>{item.key}</MenuShortcut>
                </MenuSubTrigger>
                <MenuSubContent className="max-w-56">
                  <ProfileRows profiles={profiles} openProfile={openProfile} />
                </MenuSubContent>
              </MenuSub>
            );
          return (
            <Reason key={item.key} text={item.off?.menu} side="left">
              <MenuItem className="min-h-7 data-disabled:opacity-64" disabled={!!item.off} onSelect={item.onSelect}>
                {row(item)}
                <MenuShortcut>{item.key}</MenuShortcut>
              </MenuItem>
            </Reason>
          );
        })}
      </MenuContent>
    </Menu>
  );
}

/** A row, with the reason it is off under the pointer. */
function Reason({ text, side, children }: { text?: string; side?: "left"; children: ReactNode }) {
  const t = useTranslation();
  const row = <div className="relative">{children}</div>;
  if (!text) return row;
  return (
    <Tip label={t(text)} side={side}>
      {row}
    </Tip>
  );
}

const TYPING = "input, textarea, select, [contenteditable=true], [data-terminal]";
const OVERLAY = '[role="menu"], [role="listbox"], [role="alertdialog"], [role="dialog"]:not([data-panels])';

/** Moves the keyboard to the first thing the panel can open, once the panel is there; it stays where it is when the
 * panel has tabs. */
export function focusLauncher(frames = 10) {
  const first = document.querySelector<HTMLElement>("[data-launch]:not([aria-disabled=true])");
  if (first?.checkVisibility({ visibilityProperty: true })) return first.focus();
  if (frames) requestAnimationFrame(() => focusLauncher(frames - 1));
}

/** The panel without a tab: what it can open, each at the press of its letter. */
export function PanelLauncher({ items, profiles, openProfile, covered }: Props & { covered: boolean }) {
  const t = useTranslation();
  const ground = useRef<HTMLDivElement>(null);
  const [pointed, point] = useState<string>();
  const byLetter = useEffectEvent((event: globalThis.KeyboardEvent) => {
    if (covered || event.defaultPrevented || event.repeat || event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.target instanceof Element && event.target.closest(TYPING)) return;
    if (!ground.current?.checkVisibility() || document.querySelector(OVERLAY)) return;
    const item = letterItem(items, event.key);
    if (!item) return;
    event.preventDefault();
    item.onSelect();
  });
  useEffect(() => {
    addEventListener("keydown", byLetter);
    return () => removeEventListener("keydown", byLetter);
  }, []);
  const byArrow = (event: KeyboardEvent) => {
    const rows = [...ground.current!.querySelectorAll<HTMLElement>("[data-launch]:not([aria-disabled=true])")];
    const next = nextChoice(
      event.key,
      rows.findIndex((row) => row === document.activeElement),
      rows.length,
    );
    if (next === undefined || event.metaKey || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    rows[next]!.focus();
  };
  const several = profiles.length > 1;
  return (
    <div
      ref={ground}
      role="group"
      aria-label={t("Open a surface")}
      data-surface-launcher-keys={choicesOf(items)
        .map((item) => item.key)
        .join("")}
      className="panel-launcher"
      onKeyDown={byArrow}
    >
      <div className="w-full max-w-80 py-6">
        <h2 className="mb-3 text-center font-semibold">{t("Open a surface")}</h2>
        <div
          className="relative flex flex-col gap-0.5"
          onPointerLeave={() => point(undefined)}
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget)) point(undefined);
          }}
        >
          <RowLight className="rounded-control" />
          {items.map((item) => (
            <Reason key={item.key} text={item.off?.empty}>
              <button
                type="button"
                data-launch={item.key}
                aria-disabled={!!item.off || undefined}
                data-active={(pointed === item.key && !item.off) || undefined}
                className="panel-launch press"
                onPointerEnter={() => point(item.key)}
                onFocus={() => point(item.key)}
                onClick={item.off ? undefined : item.onSelect}
              >
                <Icon name={item.icon} />
                <span className={cn("min-w-0 flex-1 truncate text-start", several && item.key === "B" && "pe-7")}>
                  {t(item.label)}
                </span>
                <Kbd>{item.key}</Kbd>
              </button>
              {several && item.key === "B" && (
                <Menu>
                  <MenuTrigger
                    aria-label={t("Open browser in a profile")}
                    title={t("Open browser in a profile")}
                    className="panel-button absolute top-1 right-8"
                  >
                    <Icon name="chevron-down" className="size-3.5" />
                  </MenuTrigger>
                  <MenuContent align="end" className="max-w-56">
                    <ProfileRows profiles={profiles} openProfile={openProfile} />
                  </MenuContent>
                </Menu>
              )}
            </Reason>
          ))}
        </div>
      </div>
    </div>
  );
}
