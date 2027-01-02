// Whose settings the page edits, and where a value comes from: the sentence over a scoped section with a menu for the
// project and, while computers are linked, menus for the environment and the checkout, and the layers button of a row.
// Adapted from T3 Code, apps/web/src/components/settings/SettingsScopeSentence.tsx and SettingInheritance.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Fragment, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import { SettingsIcon } from "./settings-icons";
import type { FieldInheritance } from "./settings-inheritance";

/** The last folder of a path: how the page names a project. */
export function folderName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}

/** The value of a menu's first option, which picks no project, environment or checkout. */
export const ALL_SCOPES = "";

export interface ScopeOption {
  readonly value: string;
  readonly label: string;
  /** Tells two options of one name apart, such as a folder's path. */
  readonly secondary?: string;
  readonly icon?: ReactNode;
}

/** The sentence: a menu for the project, then the environment's and the checkout's while computers are linked. */
export function SettingsScope({
  project,
  environment,
  onEnvironment,
  checkout,
}: {
  project: ReactNode;
  environment?: ReactNode;
  /** One environment is picked: the settings go on it, not across all. */
  onEnvironment?: boolean;
  checkout?: ReactNode;
}) {
  const t = useTranslation();
  const part = (words: string, menu: ReactNode) => (
    <span className="settings-scope-part">
      <span className="shrink-0">{words}</span>
      {menu}
    </span>
  );
  return (
    <div className="settings-scope">
      {part(t("Applying settings for"), project)}
      {environment && part(onEnvironment ? t("on") : t("across"), environment)}
      {checkout && part(t("in"), checkout)}
    </div>
  );
}

/** With more options than this, the menu is a list with a search field. */
const PLAIN_OPTIONS = 6;

export function ScopeMenu({
  name,
  all,
  options,
  value,
  search,
  notice,
  onChange,
}: {
  /** What the menu picks, for the trigger's name: "Project scope". */
  name: string;
  /** The first option, which picks none of `options`; without it one of them is always picked. */
  all?: string;
  options: readonly ScopeOption[];
  value: string;
  /** The words of the search field. */
  search: string;
  /** Where a change at this scope is saved. */
  notice?: string;
  onChange: (value: string) => void;
}) {
  const choices = all === undefined ? options : [{ value: ALL_SCOPES, label: all }, ...options];
  const picked = choices.find((option) => option.value === value) ?? choices[0];
  if (!picked) return null;
  const trigger = {
    "aria-label": `${name}: ${picked.label}`,
    title: notice,
    className: "settings-scope-trigger",
    children: (
      <>
        {picked.icon}
        <span>{picked.label}</span>
        <SettingsIcon name="chevron-down" />
      </>
    ),
  };
  if (options.length > PLAIN_OPTIONS)
    return <ScopeSearch choices={choices} value={picked.value} search={search} trigger={trigger} onChange={onChange} />;
  return (
    <Menu>
      <MenuTrigger {...trigger} />
      <MenuContent align="start" className="w-72">
        <MenuRadioGroup value={picked.value} onValueChange={(next) => onChange(String(next))}>
          {choices.map((option, index) => (
            <Fragment key={option.value}>
              <MenuRadioItem value={option.value} closeOnSelect>
                <OptionLabel option={option} />
              </MenuRadioItem>
              {index === 0 && all !== undefined && options.length > 0 && <MenuSeparator />}
            </Fragment>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

function OptionLabel({ option }: { option: ScopeOption }) {
  return (
    <span className="settings-scope-option">
      {option.icon}
      <span className="settings-scope-option-text">
        <span>{option.label}</span>
        {option.secondary && <span className="settings-scope-option-secondary">{option.secondary}</span>}
      </span>
    </span>
  );
}

function ScopeSearch({
  choices,
  value,
  search,
  trigger,
  onChange,
}: {
  choices: readonly ScopeOption[];
  value: string;
  search: string;
  trigger: { "aria-label": string; title?: string; className: string; children: ReactNode };
  onChange: (value: string) => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [highlight, setHighlight] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();
  const needle = query.trim().normalize("NFC").toLowerCase();
  const matching = needle
    ? choices.filter((option) =>
        `${option.label} ${option.secondary ?? ""} ${option.value}`.normalize("NFC").toLowerCase().includes(needle),
      )
    : choices;
  const choose = (option: ScopeOption | undefined) => {
    if (!option) return;
    setOpen(false);
    onChange(option.value);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      choose(matching[highlight]);
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const next = Math.max(0, Math.min(matching.length - 1, highlight + (event.key === "ArrowDown" ? 1 : -1)));
    setHighlight(next);
    list.current?.children[next]?.scrollIntoView({ block: "nearest" });
  };
  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (!next) return;
        setQuery("");
        setHighlight(
          Math.max(
            0,
            choices.findIndex((option) => option.value === value),
          ),
        );
      }}
    >
      <PopoverTrigger {...trigger} />
      <PopoverContent align="start" className="settings-scope-popup">
        <div className="settings-scope-search">
          <SettingsIcon name="search" />
          <input
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- the popup opens to be typed in, as T3 Code's.
            autoFocus
            role="combobox"
            aria-expanded
            aria-controls={id}
            aria-activedescendant={matching[highlight] && `${id}-${highlight}`}
            aria-label={search}
            placeholder={search}
            value={query}
            spellCheck={false}
            onChange={(event) => {
              setQuery(event.target.value);
              setHighlight(0);
            }}
            onKeyDown={onKeyDown}
          />
        </div>
        <div id={id} ref={list} role="listbox" aria-label={trigger["aria-label"]} className="settings-scope-list">
          {matching.map((option, index) => (
            <div
              key={option.value}
              id={`${id}-${index}`}
              role="option"
              aria-selected={option.value === value}
              data-highlighted={index === highlight ? "" : undefined}
              className="settings-scope-item"
              onPointerMove={() => setHighlight(index)}
              onClick={() => choose(option)}
            >
              <OptionLabel option={option} />
              {option.value === value && <SettingsIcon name="check" />}
            </div>
          ))}
        </div>
        {matching.length === 0 && <p className="settings-scope-empty">{t("No matches found.")}</p>}
      </PopoverContent>
    </Popover>
  );
}

/** The layers button of a row: the chain its value comes down, and at device scope the projects that override it. */
export function SettingInheritance({
  inheritance,
  names = {},
  describedBy,
  resetOverride,
  openProject,
}: {
  inheritance: FieldInheritance;
  /** The name of each value of a choice. */
  names?: Readonly<Record<string, string>>;
  /** The row's title. */
  describedBy?: string;
  /** Drops the project's own value, so this device's applies again. */
  resetOverride?: () => void;
  /** Shows the row at the project's scope. */
  openProject?: (path?: string) => void;
}) {
  const t = useTranslation();
  const summary = t(inheritance.message.source, inheritance.message.values);
  const { layers, overriddenBy } = inheritance;
  const effective = layers.findIndex((layer) => layer.effective);
  const accent = inheritance.state === "overridden" || overriddenBy.length > 0;
  const shown = (value: string) => {
    if (value === "On") return t("On");
    if (value === "Off") return t("Off");
    return names[value] ? t(names[value]) : value;
  };
  return (
    <Popover>
      <PopoverTrigger
        render={<Button variant="ghost" size="icon-2xs" />}
        aria-label={t("{overrideSummary}. Show where this value comes from", { overrideSummary: summary })}
        aria-describedby={describedBy}
        title={summary}
        data-accent={accent ? "" : undefined}
        className="settings-micro"
      >
        <SettingsIcon name="layers" />
      </PopoverTrigger>
      <PopoverContent align="start" className="settings-inheritance">
        <div className="settings-inheritance-part">
          {layers.length === 0 ? (
            <p className="settings-row-description">{summary}</p>
          ) : (
            <ol role="list" className="settings-inheritance-layers">
              {layers.map((layer, index) => (
                <li key={layer.key} data-effective={layer.effective ? "" : undefined}>
                  <span>{layer.key === "device" || layer.key === "default" ? t(layer.label) : layer.label}</span>
                  <span className="settings-inheritance-value">
                    {/* A layer over the one in effect sets nothing; one under it may be hidden by it. */}
                    <span>
                      {layer.value === null
                        ? effective < 0 || index < effective
                          ? t("Inherits")
                          : ""
                        : shown(layer.value)}
                    </span>
                    {layer.effective ? <SettingsIcon name="check" /> : <span className="settings-inheritance-spacer" />}
                  </span>
                </li>
              ))}
            </ol>
          )}
        </div>
        {overriddenBy.length > 0 && (
          <div className="settings-inheritance-part">
            <div className="settings-inheritance-overridden">
              <span>{t("Overridden by")}</span>
              {resetOverride && (
                <Button variant="ghost" size="xs" onClick={resetOverride}>
                  {overriddenBy.length === 1 ? t("Reset it") : t("Reset all")}
                </Button>
              )}
            </div>
            <ul className="settings-inheritance-projects">
              {overriddenBy.map((entry) => (
                <li key={entry.path ?? entry.project}>
                  {openProject ? (
                    <button
                      type="button"
                      className="settings-link"
                      title={entry.path}
                      onClick={() => openProject(entry.path)}
                    >
                      {entry.project}
                    </button>
                  ) : (
                    <span>{entry.project}</span>
                  )}
                  <span>{shown(entry.value)}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
