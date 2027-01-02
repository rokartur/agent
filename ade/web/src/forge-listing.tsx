// The frame of a list of pull requests or issues: its controls, which move into the title bar once the list is scrolled
// past them, the menu of a row, and the button that files an issue. After T3 Code's PullRequestsColumn.tsx at 146d4b69.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button, buttonClass } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, useContextMenu } from "@rokartur/ui/context-menu";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { cn } from "cn";
import { useEffect, useEffectEvent, useRef, useState, type ReactNode, type Ref } from "react";
import { createPortal } from "react-dom";
import type { ForgeKind } from "./forge-ipc";
import type { Listed } from "./forge-list-model";
import { isWeb } from "./forge-model";
import { copy, Hint } from "./forge-panel-parts";
import { kindIcon } from "./forge-row";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import "./settings-page.css";
import { linkState } from "./thread-links-model";

const FLOATING = '[role="menu"], [role="listbox"], [role="dialog"]:not([data-panels]), [role="alertdialog"]';

export function Listing({
  whole,
  titleBar,
  heading,
  search,
  searching,
  covered,
  finds,
  speed,
  scope,
  refresh,
  toggle,
  controls,
  children,
}: {
  /** The window's whole page, whose controls move into its title bar. */
  whole: boolean;
  titleBar?: HTMLElement | null;
  heading: string;
  search: (ref: Ref<HTMLInputElement>) => ReactNode;
  searching: boolean;
  /** Behind an item that has the page to itself. */
  covered: boolean;
  /** Whether Cmd+F or Ctrl+F goes to the search. */
  finds: boolean;
  /** Shift is held, and the rows show their quick actions. */
  speed: boolean;
  /** The two filters the title bar keeps in reach. */
  scope: ReactNode;
  refresh: ReactNode;
  toggle: ReactNode;
  controls: ReactNode;
  children: ReactNode;
}) {
  const t = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const barField = useRef<HTMLInputElement>(null);
  const typesInBar = useRef(false);
  const [scrolled, setScrolled] = useState(false);
  const [opened, setOpened] = useState(false);
  const condensed = whole && scrolled && !covered;
  if (opened && !condensed) setOpened(false);
  const expanded = opened || searching;
  useEffect(() => {
    const seen = new IntersectionObserver(([entry]) => setScrolled(!entry!.isIntersecting), {
      root: scroller.current,
    });
    seen.observe(mark.current!);
    return () => seen.disconnect();
  }, []);
  // A search typed in the title bar can leave so few rows that the list is not scrolled any more, and its field goes.
  useEffect(() => {
    if (condensed || !typesInBar.current) return;
    typesInBar.current = false;
    field.current?.focus();
  }, [condensed]);
  const find = useEffectEvent((event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key.toLowerCase() !== "f" || event.shiftKey || event.altKey) return;
    if (event.metaKey === event.ctrlKey || covered || document.querySelector(FLOATING)) return;
    event.preventDefault();
    if (condensed && !expanded) return setOpened(true);
    const input = condensed ? barField.current : field.current;
    input?.focus();
    input?.select();
  });
  useEffect(() => {
    if (!finds) return;
    window.addEventListener("keydown", find);
    return () => window.removeEventListener("keydown", find);
  }, [finds]);
  return (
    <div
      inert={covered}
      data-speed={speed || undefined}
      className="group/forge-list @container/forge-list relative flex min-h-0 min-w-0 flex-1 flex-col"
    >
      {titleBar &&
        createPortal(
          <>
            <h1 className={cn("min-w-0 truncate", condensed && expanded && "sr-only")}>{heading}</h1>
            {condensed && (
              <>
                {!expanded && (
                  <span aria-hidden className="flex-none text-muted/70">
                    /
                  </span>
                )}
                {scope}
              </>
            )}
          </>,
          titleBar,
        )}
      {whole && (
        <div className="absolute -top-(--title-height) right-[calc(13px+var(--window-caption))] z-1 flex h-(--title-height) items-center gap-1.5">
          {condensed && (
            <>
              {expanded ? (
                <div
                  className="w-56"
                  onFocus={() => (typesInBar.current = true)}
                  onBlur={() => {
                    typesInBar.current = false;
                    setOpened(false);
                  }}
                >
                  {search((input) => {
                    barField.current = input;
                    if (input && opened && !searching) input.focus();
                  })}
                </div>
              ) : (
                <Hint text={t("Search")}>
                  <Button
                    variant="ghost"
                    aria-label={t("Search")}
                    className="size-7 min-h-7 px-0"
                    onClick={() => setOpened(true)}
                  >
                    <Icon name="search" className="size-4 text-muted" />
                  </Button>
                </Hint>
              )}
              {refresh}
            </>
          )}
          {toggle}
        </div>
      )}
      <div ref={scroller} className={whole ? "settings-scroll" : "min-h-0 flex-1 overflow-y-auto"}>
        <div
          className={cn(
            "mx-auto flex min-h-full w-full max-w-6xl flex-col gap-4",
            whole ? "px-5 pt-6 pb-12 sm:px-6" : "p-4",
          )}
        >
          <div className="flex flex-wrap items-center gap-2">
            <div className="min-w-0 basis-full @lg/forge-list:min-w-48 @lg/forge-list:flex-1 @lg/forge-list:basis-0">
              {search(field)}
            </div>
            <div className="flex flex-wrap items-center gap-2">{controls}</div>
          </div>
          <div ref={mark} aria-hidden className="-mt-4 h-px w-full flex-none" />
          {children}
        </div>
      </div>
    </div>
  );
}

/** The menu of the row under the pointer, one for the whole list. */
export function RowMenu({
  rows,
  browse,
  children,
}: {
  rows: Listed[];
  browse: (row: Listed) => void;
  children: ReactNode;
}) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const row = rows.find((each) => each.key === name);
  const items = row
    ? [
        {
          id: "copy-number",
          icon: <Icon name="hash" className="size-4" />,
          label: t("Copy number"),
          onSelect: () => copy(`#${row.number}`, t),
        },
        ...(isWeb(row.url)
          ? [
              {
                id: "copy-link",
                icon: <Icon name="copy" className="size-4" />,
                label: t("Copy link"),
                onSelect: () => copy(row.url, t),
              },
              {
                id: "open",
                icon: <Icon name="external-link" className="size-4" />,
                label: t("Open in browser"),
                onSelect: () => browse(row),
              },
            ]
          : []),
      ]
    : [];
  return (
    <ContextMenuRoot label={t("Actions")} items={items}>
      <RowTarget choose={setName} has={(key) => rows.some((each) => each.key === key)}>
        {children}
      </RowTarget>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );
}

function RowTarget({
  choose,
  has,
  children,
}: {
  choose: (name: string) => void;
  has: (name: string) => boolean;
  children: ReactNode;
}) {
  const { actions } = useContextMenu();
  return (
    <div
      onContextMenu={(event) => {
        const name = (event.target as Element).closest<HTMLElement>("[data-row]")?.dataset.row ?? "";
        if (!has(name)) return;
        event.preventDefault();
        choose(name);
        // The menu key gives no place: the menu opens under the row that has the focus.
        const at = (event.target as Element).getBoundingClientRect();
        actions.showMenu(event.clientX || at.left + 12, event.clientY || at.bottom);
      }}
    >
      {children}
    </div>
  );
}

/** What the panel beside the list shows, in the title bar's row. */
export function SideHead({ kind, name, row }: { kind: ForgeKind; name: string; row?: Listed }) {
  const mark = row && kind === "pull_requests" ? linkState({ state: row.state, pull: row }) : undefined;
  return (
    <>
      <Icon name={mark?.icon ?? kindIcon(kind)} className={cn("size-4 flex-none", mark?.tone ?? "text-muted")} />
      <span className="truncate tabular-nums">{name}</span>
    </>
  );
}

/** Files an issue: at once where there is one place for it, else in the one that is picked. */
export function NewIssueButton<Filing>({
  targets,
  pick,
}: {
  targets: { label: string; filing: Filing }[];
  pick: (filing: Filing) => void;
}) {
  const t = useTranslation();
  const label = t("New issue");
  const icon = <Icon name="plus" className="size-4 text-muted" />;
  if (targets.length === 1)
    return (
      <Hint text={label}>
        <Button variant="secondary" aria-label={label} className="size-8 px-0" onClick={() => pick(targets[0]!.filing)}>
          {icon}
        </Button>
      </Hint>
    );
  return (
    <Menu>
      <MenuTrigger
        aria-label={label}
        title={label}
        className={cn(buttonClass({ variant: "secondary" }), "size-8 px-0")}
      >
        {icon}
      </MenuTrigger>
      <MenuContent align="end">
        {targets.map(({ label: name, filing }) => (
          <MenuItem key={name} onSelect={() => pick(filing)}>
            {name}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}
