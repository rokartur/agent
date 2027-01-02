// The settings navigation: the search field over the sections in their groups, and under 47rem an icon rail whose
// search opens over the page. `/` and mod+f focus the search, the arrows move over the sections and the results.
// Adapted from T3 Code, apps/web/src/components/settings/SettingsSidebarNav.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// T3 Code's footer, the T3 Connect account, has no counterpart here.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Kbd } from "@rokartur/ui/kbd";
import { RowLight } from "@rokartur/ui/row-light";
import { HotkeysProvider, useHotkeys } from "@tanstack/react-hotkeys";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";
import { useTranslation } from "./internationalization";
import { SettingsIcon } from "./settings-icons";
import { escapeStep, searchKeyAction, searchShortcut, sectionFocusTarget } from "./settings-nav-model";
import { searchSettings, type SettingsSearchItem } from "./settings-search";
import { sectionLabel, type SettingsNavGroup, type SettingsSectionMeta } from "./settings-sections";
import { SlidingFill } from "./sliding-fill";

/** Under this width of the page the navigation is an icon rail. A 1024 px window leaves it 767 px beside the threads. */
const NARROW_REM = 47;

/** A dialog, a menu or a list that keeps its own keys while it is open. */
export const SETTINGS_POPUPS =
  '[role="dialog"]:not(.page-modal),[role="alertdialog"], [role="menu"], [role="listbox"]:not(#settings-search-results)';

/**
 * Where `/` and the find shortcut are not the search's, as in T3 Code: inside such a popup, and on the control that
 * records a keybinding, whose keys are its own.
 */
const KEEPS_SEARCH_SHORTCUTS = `${SETTINGS_POPUPS}, [data-keybinding-capture]`;

function useNarrowSettings(nav: RefObject<HTMLElement | null>) {
  const [narrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const page = nav.current?.closest(".settings-page");
    if (!page) return;
    const measure = () => {
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
      setNarrow(page.clientWidth < NARROW_REM * rem);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(page);
    return () => observer.disconnect();
  }, [nav]);
  return narrow;
}

export interface SettingsNavProps {
  readonly mcpErrors?: number;
  readonly groups: readonly SettingsNavGroup[];
  readonly sections: readonly SettingsSectionMeta[];
  /** The rows the search knows. */
  readonly items: readonly SettingsSearchItem[];
  /** The id of the section whose entry is marked. */
  readonly current: string;
  /** Opens a section, at a row when `hash` names one. */
  readonly open: (section: string, hash?: string) => void;
}

export function SettingsNav(props: SettingsNavProps) {
  // A scope of its own: while Settings is open its `/` wins over a page's under it, and nothing else is suspended.
  return (
    <HotkeysProvider scope="settings-search">
      <Navigation {...props} />
    </HotkeysProvider>
  );
}

function Navigation({ mcpErrors = 0, groups, sections, items, current, open }: SettingsNavProps) {
  const t = useTranslation();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [compactOpen, setCompactOpen] = useState(false);
  const [focusRequest, setFocusRequest] = useState(0);
  const nav = useRef<HTMLElement>(null);
  const narrow = useNarrowSettings(nav);
  const input = useRef<HTMLInputElement>(null);
  /** Whether the highlighted result moved by the keyboard, so it scrolls into view; the pointer does not scroll. */
  const follow = useRef(false);

  const searching = query.trim().length > 0;
  const expanded = narrow && compactOpen;
  // A window that became wide has no overlay to keep, and a narrow one searches only in its overlay.
  if (!narrow && compactOpen) setCompactOpen(false);
  if (narrow && searching && !compactOpen) setQuery("");

  const results = useMemo(
    () =>
      searching
        ? searchSettings(query, items, {
            label: (section) => sectionLabel(sections, section),
            translate: (source) => t(source),
          })
        : [],
    [searching, query, items, sections, t],
  );
  const shown = Math.min(active, Math.max(results.length - 1, 0));
  const activeResult = searching ? results[shown] : undefined;

  const search = (value: string) => {
    setQuery(value);
    setActive(0);
  };
  const leave = () => {
    search("");
    setCompactOpen(false);
  };
  const focusSearch = () => {
    if (narrow) setCompactOpen(true);
    // The field of the rail is hidden until the overlay opens: the focus follows the commit.
    setFocusRequest((request) => request + 1);
  };
  useEffect(() => {
    if (!focusRequest) return;
    input.current?.focus();
    input.current?.select();
  }, [focusRequest]);

  useEffect(() => {
    if (!follow.current || !activeResult) return;
    follow.current = false;
    document.getElementById(resultId(activeResult))?.scrollIntoView?.({ block: "nearest" });
  }, [activeResult]);

  const shortcut = (event: KeyboardEvent) => {
    const target = event.target instanceof Element ? event.target : null;
    const editable = !!target?.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])');
    const insidePopup = !!target?.closest(KEEPS_SEARCH_SHORTCUTS);
    if (!searchShortcut(event, { editable, insidePopup })) return;
    event.preventDefault();
    focusSearch();
  };
  useHotkeys(
    [
      { hotkey: "/", callback: shortcut },
      { hotkey: "Mod+F", callback: shortcut },
    ],
    // The model decides and prevents the default itself: a key it leaves alone still types.
    { preventDefault: false, conflictBehavior: "allow" },
  );

  const mcpAlert =
    mcpErrors === 1
      ? t("{count} MCP server needs attention", { count: mcpErrors })
      : t("{count} MCP servers need attention", { count: mcpErrors });
  const choose = (section: string, hash?: string) => {
    leave();
    open(section, hash);
  };

  const onSearchKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    const action = searchKeyAction({
      key: event.key,
      query,
      repeat: event.repeat,
      composing: event.nativeEvent.isComposing,
      count: results.length,
      active: shown,
    });
    if (!action) return;
    event.preventDefault();
    event.stopPropagation();
    if (action.type === "clear") search("");
    else if (action.type === "move") {
      follow.current = true;
      setActive(action.index);
    } else {
      const result = results[action.index];
      if (result) choose(result.section, result.targetId ?? result.id);
    }
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape") {
      const step = escapeStep({
        searching,
        compactOpen,
        narrow,
        fromNavigation: true,
        composing: event.nativeEvent.isComposing,
        popupOpen: false,
        ownedBySection: false,
      });
      // Closing is the page's; the steps before it end here, so a page under the navigation does not close on them.
      if (step !== "clear-search" && step !== "collapse-search") return;
      event.preventDefault();
      event.stopPropagation();
      if (step === "clear-search") search("");
      else setCompactOpen(false);
      return;
    }
    const entries = [...(nav.current?.querySelectorAll<HTMLButtonElement>("button[data-settings-section]") ?? [])];
    const index = entries.indexOf(event.target as HTMLButtonElement);
    if (index < 0 || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const next = sectionFocusTarget(event.key, index, entries.length);
    if (next === undefined) return;
    // The arrows are the navigation's here, not a list's under the page.
    event.preventDefault();
    event.stopPropagation();
    entries[next]?.focus();
  };

  return (
    <nav
      ref={nav}
      aria-label={t("Settings pages")}
      className="settings-nav"
      data-compact-open={expanded ? "" : undefined}
      onKeyDown={onKeyDown}
      onBlur={(event) => {
        if (!compactOpen || searching) return;
        const next = event.relatedTarget;
        if (next instanceof Node && event.currentTarget.contains(next)) return;
        setCompactOpen(false);
      }}
      onMouseDown={(event) => {
        // A press on the overlay's own surface keeps the focus in the field.
        if (expanded && event.target !== input.current && !(event.target as Element).closest("button"))
          event.preventDefault();
      }}
      onClick={(event) => {
        if (expanded && !(event.target as Element).closest("button, input")) leave();
      }}
    >
      <div className="settings-nav-scroll">
        <div className="settings-nav-stack">
          <div className="settings-nav-search field border">
            <SettingsIcon name="search" />
            <input
              ref={input}
              type="text"
              role="combobox"
              aria-label={t("Search settings")}
              placeholder={t("Search")}
              aria-autocomplete="list"
              aria-expanded={searching}
              aria-controls="settings-search-results"
              aria-activedescendant={activeResult ? resultId(activeResult) : undefined}
              autoComplete="off"
              autoCorrect="off"
              spellCheck={false}
              value={query}
              onChange={(event) => search(event.target.value)}
              onFocus={() => {
                if (narrow) setCompactOpen(true);
              }}
              onKeyDown={onSearchKeyDown}
            />
            {searching ? (
              <Button
                variant="ghost"
                size="icon-2xs"
                aria-label={t("Clear settings search")}
                className="settings-nav-clear"
                onClick={() => {
                  search("");
                  input.current?.focus();
                }}
              >
                <SettingsIcon name="x" className="size-3" />
              </Button>
            ) : (
              <Kbd aria-hidden>/</Kbd>
            )}
          </div>
          {searching ? (
            results.length === 0 ? (
              <p role="status" className="settings-nav-empty">
                {t("No settings found")}
              </p>
            ) : (
              <div className="relative">
                <RowLight className="bg-selected" />
                <ul
                  id="settings-search-results"
                  role="listbox"
                  aria-label={t("Settings search results")}
                  className="settings-nav-list"
                >
                  {results.map((item, index) => {
                    const section = sections.find((known) => known.id === item.section);
                    return (
                      <li key={`${item.section}:${item.id}`} role="presentation">
                        <button
                          type="button"
                          id={resultId(item)}
                          role="option"
                          aria-selected={index === shown}
                          data-highlighted={index === shown ? "" : undefined}
                          tabIndex={-1}
                          className="settings-nav-item settings-nav-result"
                          onMouseMove={() => {
                            if (index !== shown) setActive(index);
                          }}
                          onClick={() => choose(item.section, item.targetId ?? item.id)}
                        >
                          <SettingsIcon name={section?.icon ?? "settings-2"} />
                          <span className="settings-nav-result-text">
                            <span className="settings-nav-label">{t(item.title)}</span>
                            <span className="settings-nav-result-section">{t(section?.title ?? item.section)}</span>
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </div>
            )
          ) : (
            <div className="settings-nav-groups">
              <SlidingFill of={current} className="settings-nav-fill" />
              <button
                type="button"
                aria-label={t("Search settings")}
                className="settings-nav-item settings-nav-compact"
                onClick={focusSearch}
              >
                <SettingsIcon name="search" />
              </button>
              {mcpErrors > 0 && groups.some((group) => group.sections.some((section) => section.id === "tools")) && (
                <button
                  type="button"
                  title={expanded || !narrow ? undefined : mcpAlert}
                  className="settings-nav-item settings-nav-alert"
                  onClick={() => choose("tools", "mcp-failures")}
                >
                  <SettingsIcon name="circle-alert" />
                  <span className="settings-nav-label">{mcpAlert}</span>
                </button>
              )}
              {groups.map((group, index) => (
                <div key={group.heading} className="settings-nav-group">
                  <h3
                    id={`settings-nav-group-${index}`}
                    className={group.headingHidden ? "settings-sr-only" : "settings-nav-heading"}
                  >
                    {t(group.heading)}
                  </h3>
                  <div role="group" aria-labelledby={`settings-nav-group-${index}`}>
                    <ul className="settings-nav-list">
                      {group.sections.map((section) => (
                        <li key={section.id}>
                          <button
                            type="button"
                            data-key={section.id}
                            data-settings-section={`/settings/${section.id}`}
                            aria-current={section.id === current ? "page" : undefined}
                            data-active={section.id === current ? "" : undefined}
                            title={expanded || !narrow ? undefined : t(section.title)}
                            className="settings-nav-item"
                            onClick={() => choose(section.id)}
                          >
                            <SettingsIcon name={section.icon} />
                            <span className="settings-nav-label">{t(section.title)}</span>
                          </button>
                        </li>
                      ))}
                    </ul>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </nav>
  );
}

// Several rows may land on one element, so a result is named by its row.
const resultId = (item: SettingsSearchItem) => `settings-search-result-${item.section}-${item.id}`;
