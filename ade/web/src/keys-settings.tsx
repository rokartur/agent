// Settings → Keybindings, after T3 Code's KeybindingsSettings.tsx at 3f4e5a2: every rule of keybindings.json and
// every command, grouped and searchable, each editable in place (its key recorded, its when condition typed) with the
// commands the key would collide with, Reset to default, Unassign and Remove, a new keybinding, and the file itself.
// As T3 Code draws it: a section with the search, Add keybinding and the file, then a section for each group of rows,
// each row Settings' own with its condition under the title and its key as caps. Saves go through editKeyFile, so an
// edit made in the file by hand meanwhile stays.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import {
  ComboboxChevron,
  ComboboxControl,
  ComboboxInput,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxPopup,
  ComboboxRoot,
  ComboboxSearchIcon,
  type ComboboxOption,
} from "@rokartur/ui/combobox";
import { Kbd } from "@rokartur/ui/kbd";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useHotkeyRecorder } from "@tanstack/react-hotkeys";
import { useQueryClient } from "@tanstack/react-query";
import { useDeferredValue, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import {
  COMMANDS,
  label,
  labelParts,
  recorded,
  RULE_CONTEXT,
  useRuleContext,
  useKeyState,
  type CommandId,
} from "./keys";
import { T3_COMMAND_ALIASES } from "./keys-aliases";
import { editKeyFile, useKeyFile, useKeyFileReload } from "./keys-file";
import {
  oldAgentReads,
  parseKey,
  parseWhen,
  removeIssue,
  t3Key,
  whenError,
  type Edit,
  type KeyIssue,
  type KeyState,
} from "./keys-rules";
import {
  conflictText,
  draftConflicts,
  filterRows,
  groupRows,
  keyRows,
  removeRow,
  resetRow,
  rowActions,
  saveRow,
  unassignRow,
  unknownConditions,
  unknownConditionText,
  type KeyRow,
} from "./keys-settings-model";
import { failureText, openKeyFileOrWarn } from "./keys-warning";
import { WhenBuilder } from "./keys-when-builder";
import { Switch } from "@rokartur/ui/switch";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { SettingsIcon } from "./settings-icons";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";

/** A row's key and condition as the editor has them; the row's own until changed. */
type Draft = { key: string; when: string };

/** The id of the row a new keybinding is drafted in. */
const NEW = "new";

/** The commands a new keybinding may take, by title, found by title, id and T3 Code's name for it. */
const COMMAND_OPTIONS: ComboboxOption[] = COMMANDS.map((command) => ({
  value: command.id,
  label: command.title,
  keywords: [
    command.id,
    command.title,
    ...Object.entries(T3_COMMAND_ALIASES)
      .filter(([, id]) => id === command.id)
      .map(([name]) => name),
  ],
})).toSorted((left, right) => left.label.localeCompare(right.label, "en"));

/** The key pressed in the recorder in T3 Code's words; null for one no rule can name. */
function recordedKey(event: globalThis.KeyboardEvent) {
  const text = recorded(event);
  const parsed = text ? parseKey(text, RULE_CONTEXT.mac) : null;
  return parsed?.ok ? t3Key(parsed.value, RULE_CONTEXT.mac) : null;
}

/** What is wrong with a draft, as the editor says it under the row; empty for nothing. */
function draftProblem(t: ReturnType<typeof useTranslation>, rows: readonly KeyRow[], command: CommandId, draft: Draft) {
  const invalidWhen = whenError(draft.when, t);
  if (invalidWhen) return { blocking: true, text: invalidWhen };
  const when = draft.when.trim() ? (parseWhen(draft.when) ?? undefined) : undefined;
  const unknown = unknownConditionText(unknownConditions(when), t);
  if (!draft.key.trim()) return { blocking: false, text: unknown };
  const parsed = parseKey(draft.key, RULE_CONTEXT.mac, t);
  if (!parsed.ok) return { blocking: true, text: parsed.error };
  const conflicts = conflictText(draftConflicts(rows, command, { stroke: parsed.value, when }), t);
  return { blocking: false, text: [unknown, conflicts].filter(Boolean).join(" ") };
}

/** A key as T3 Code's KeybindingPill draws it: a cap for each part, in the words of the window's hints. */
function KeyCaps({ text }: { text: string }) {
  const parsed = parseKey(text, RULE_CONTEXT.mac);
  if (!parsed.ok) return null;
  const parts = labelParts(parsed.value);
  return (
    <span aria-hidden className="inline-flex items-center gap-1">
      {parts.map((part, index) => (
        <Kbd key={index === parts.length - 1 ? "key" : part}>
          <span>{part}</span>
        </Kbd>
      ))}
    </span>
  );
}

/** A row's condition, "Always" without one, on a button that opens its builder, as T3 Code's WhenClauseControl. */
function WhenControl({
  label,
  when,
  disabled,
  onChange,
}: {
  label: string;
  when: string;
  disabled: boolean;
  onChange: (when: string) => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <span className="flex h-6 min-w-0 items-center gap-1.5">
      <span className="text-xs leading-none text-muted/70">{t("When")}</span>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          disabled={disabled}
          aria-label={label}
          data-set={when ? "" : undefined}
          className="settings-when"
        >
          <span>{when || t("Always")}</span>
          <SettingsIcon name="chevron-down" />
        </PopoverTrigger>
        <PopoverContent align="start" sideOffset={6} className="w-auto max-w-none">
          <WhenBuilder when={when} onChange={onChange} onDone={() => setOpen(false)} />
        </PopoverContent>
      </Popover>
    </span>
  );
}

/** What of keybindings.json the window skips, each with the way to take it out of the file. */
function IssuesSection({
  issues,
  busy,
  onRemove,
}: {
  issues: readonly KeyIssue[];
  busy: boolean;
  onRemove: (issue: KeyIssue) => void;
}) {
  const t = useTranslation();
  if (issues.length === 0) return null;
  return (
    <SettingsSection
      id="keybinding-issues"
      title={
        <span className="flex items-center gap-2">
          <SettingsIcon name="triangle-alert" className="text-warning" />
          {t("Needs attention")}
        </span>
      }
      description={
        issues.some(ownEntry)
          ? t("Agent ignores these entries in keybindings.json until they are fixed or removed.")
          : undefined
      }
    >
      <SettingsGroup>
        {issues.map((issue) => {
          const name = issueName(issue, t);
          return (
            <SettingsRow
              key={`${issue.id}:${issue.index}:${issue.message}`}
              title={<span className="font-mono break-all">{name}</span>}
              description={issue.message}
              control={
                ownEntry(issue) ? (
                  <Button
                    size="sm"
                    variant="secondary"
                    disabled={busy}
                    aria-label={t("Remove {name}", { name })}
                    onClick={() => onRemove(issue)}
                  >
                    {t("Remove")}
                  </Button>
                ) : undefined
              }
            />
          );
        })}
      </SettingsGroup>
    </SettingsSection>
  );
}

/** The problem is one entry's, which can leave the file, not the whole file's. */
const ownEntry = (issue: KeyIssue) => issue.id !== undefined || issue.index !== undefined;

function issueName(issue: KeyIssue, t: ReturnType<typeof useTranslation>) {
  if (issue.id !== undefined) return issue.id;
  return issue.index === undefined ? "keybindings.json" : t("Entry {position}", { position: issue.index + 1 });
}

/** A key as the editor names it to assistive tech: the hint's words. */
function spoken(text: string) {
  const parsed = parseKey(text, RULE_CONTEXT.mac);
  return parsed.ok ? label(parsed.value) : "";
}

/** The two groups to come, as T3 Code's KeybindingsGroupsSkeleton. */
function KeysSkeleton() {
  return (
    <div aria-hidden className="settings-keys-skeleton">
      <span />
      <span />
      <span />
      <span />
    </div>
  );
}

/** `locked` at a project's scope: keybindings.json is this computer's own file. */
export function KeybindingsSettings({ locked }: { locked: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  useKeyFileReload();
  const { data: file, isPending: pending } = useKeyFile();
  const state = useKeyState();
  const context = useRuleContext();
  const { adeNavigationKeys } = useDevicePreferences();
  const rows = useMemo(() => keyRows(state, context), [state, context]);
  const [query, setQuery] = useState("");
  // Building the rows takes a frame; the search keeps up with typing.
  const groups = useDeferredValue(useMemo(() => groupRows(filterRows(rows, query, undefined, t)), [rows, query, t]));
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  // As in T3 Code, a new keybinding names no command until one is picked.
  const [newCommand, setNewCommand] = useState<CommandId | "">("");
  const [adding, setAdding] = useState(false);
  const [saving, setSaving] = useState<string | null>(null);
  const [recording, setRecording] = useState<string | null>(null);
  const target = useRef<string | null>(null);
  target.current = recording;
  const legacy = !!file?.legacy;
  const broken = state.document.format === "broken";
  const readOnly = legacy || broken;
  // Each command's keys, for the command picker: T3 Code lists them beside every command.
  const shortcuts = useMemo(() => {
    const byCommand = new Map<string, KeyRow[]>();
    for (const row of rows)
      if (row.rule && !row.unassigned) byCommand.set(row.command, [...(byCommand.get(row.command) ?? []), row]);
    return byCommand;
  }, [rows]);

  // An unassigned row starts empty under its default condition, which a new key there takes, as in T3 Code.
  const baseline = (row: KeyRow | null): Draft =>
    !row
      ? { key: "", when: "" }
      : row.unassigned
        ? { key: "", when: row.defaultWhen }
        : { key: row.key, when: row.when };
  const draftOf = (row: KeyRow | null): Draft => drafts[row?.id ?? NEW] ?? baseline(row);
  const setDraft = (id: string, draft: Partial<Draft>, base: Draft) =>
    setDrafts((all) => ({ ...all, [id]: { ...base, ...all[id], ...draft } }));
  const dropDraft = (id: string) =>
    setDrafts((all) => {
      const rest = { ...all };
      delete rest[id];
      return rest;
    });
  const rowOf = (id: string) => rows.find((each) => each.id === id) ?? null;

  // TanStack's recorder pauses every registered key while it listens, so a key recorded here runs no command, and it
  // records the key's place, as keybindings.json names keys. Escape, and Backspace that records nothing, stop it and
  // put the row's own key back, as T3 Code's Escape in its key field does.
  const revert = () => {
    const id = target.current;
    setRecording(null);
    if (!id) return;
    const row = id === NEW ? null : rowOf(id);
    setDraft(id, { key: baseline(row).key }, draftOf(row));
  };
  const recorder = useHotkeyRecorder({
    recordBy: "code",
    onRecord: (_hotkey, context) => {
      const id = target.current;
      const key = recordedKey(context.event);
      setRecording(null);
      if (!id || !key) return;
      const row = id === NEW ? null : rowOf(id);
      setDraft(id, { key }, draftOf(row));
    },
    onCancel: revert,
    onClear: revert,
  });
  const record = (id: string) => {
    if (readOnly) return;
    setRecording(id);
    target.current = id;
    recorder.startRecording();
  };

  const apply = async (id: string, edit: (current: KeyState) => Edit, failure: "save" | "remove") => {
    setSaving(id);
    try {
      await editKeyFile(client, context, edit);
      dropDraft(id);
      if (id === NEW) {
        setAdding(false);
        setNewCommand("");
      }
    } catch (error) {
      notify({
        type: "error",
        title: failure === "save" ? t("Unable to save keybinding") : t("Unable to remove keybinding"),
        description:
          failureText(error) ||
          (failure === "save" ? t("The keybinding was not saved.") : t("The keybinding was not removed.")),
      });
    } finally {
      setSaving(null);
    }
  };
  const save = (row: KeyRow | null, command: CommandId) => {
    const draft = draftOf(row);
    void apply(
      row?.id ?? NEW,
      (current) => saveRow(current, row, { command, key: draft.key, when: draft.when }, context),
      "save",
    );
  };
  const cancelNew = () => {
    if (recording === NEW) {
      recorder.stopRecording();
      setRecording(null);
    }
    dropDraft(NEW);
    setAdding(false);
    setNewCommand("");
  };

  // T3 Code's search: Escape clears it, then leaves it, and never ends an input method's composition by clearing.
  const searchKeys = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== "Escape" || event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    if (query || event.repeat) {
      event.stopPropagation();
      setQuery("");
    } else event.currentTarget.blur();
  };

  /** The command a row's controls name: the row's, or the new keybinding's once one is picked. */
  const nameOf = (row: KeyRow | null, command: CommandId | "") => {
    const title = row?.title ?? COMMANDS.find((each) => each.id === command)?.title;
    return title ? t(title) : null;
  };

  const whenField = (row: KeyRow | null, command: CommandId | "") => {
    const id = row?.id ?? NEW;
    const draft = draftOf(row);
    const name = nameOf(row, command);
    return (
      <WhenControl
        label={name ? t("Edit when clause for {command}", { command: name }) : t("Edit when clause for new keybinding")}
        when={draft.when}
        disabled={readOnly}
        onChange={(when) => setDraft(id, { when }, draft)}
      />
    );
  };

  const problemOf = (row: KeyRow | null, command: CommandId | "") => {
    const problem = command ? draftProblem(t, rows, command, draftOf(row)) : null;
    if (!problem?.text) return null;
    return (
      <p role={problem.blocking ? "alert" : "status"} className="text-xs text-warning">
        {problem.text}
      </p>
    );
  };

  /** The key and its Save, as T3 Code's KeybindingKeyControl: caps at rest, the prompt while recording. */
  const keyControl = (row: KeyRow | null, command: CommandId | "") => {
    const id = row?.id ?? NEW;
    const draft = draftOf(row);
    const base = baseline(row);
    const dirty = draft.key !== base.key || draft.when !== base.when;
    const problem = command ? draftProblem(t, rows, command, draft) : null;
    const active = recording === id && recorder.isRecording;
    const shown = draft.key.trim() ? spoken(draft.key) : "";
    const name = nameOf(row, command);
    const state = active ? t("Press shortcut") : shown || t("Unassigned");
    const caps = !active && !!shown;
    const spelled = name
      ? t("Keybinding for {command}: {shortcut}", { command: name, shortcut: state })
      : t("Keybinding for new keybinding: {shortcut}", { shortcut: state });
    return (
      <>
        {(dirty || !row) && (
          <Button
            size="sm"
            disabled={readOnly || saving === id || !command || !draft.key.trim() || !!problem?.blocking}
            onClick={() => command && save(row, command)}
          >
            {saving === id ? t("Saving") : t("Save")}
          </Button>
        )}
        <button
          type="button"
          data-keybinding-capture=""
          data-recording={active || undefined}
          disabled={readOnly}
          aria-label={caps ? undefined : spelled}
          onClick={() => (active ? recorder.stopRecording() : record(id))}
          onBlur={() => active && recorder.stopRecording()}
          className="press relative inline-flex h-7 min-w-24 items-center justify-center rounded-md border border-transparent px-1.5 text-sm text-secondary hover:border-border hover:bg-hover disabled:opacity-60 data-recording:w-44 data-recording:justify-start data-recording:border-accent data-recording:bg-accent-subtle data-recording:font-mono data-recording:text-xs data-recording:text-accent-ink"
        >
          {caps ? (
            <>
              {/* Caps have no "+" between them, so as an aria-label the name would not contain what is shown. */}
              <span className="sr-only">{spelled}</span>
              <KeyCaps text={draft.key} />
            </>
          ) : (
            state
          )}
        </button>
      </>
    );
  };

  const rowMenu = (row: KeyRow) => {
    const actions = rowActions(row);
    if (readOnly || (!actions.reset && !actions.unassign && !actions.remove)) return null;
    const busy = saving === row.id;
    return (
      // As T3 Code's KeybindingHoverRowMenu: there while the row is pointed at or holds the focus, or the menu is open.
      <span className="flex items-center opacity-0 transition-opacity group-hover/row:opacity-100 group-focus-within/row:opacity-100 has-[[aria-expanded=true]]:opacity-100 pointer-coarse:opacity-100">
        <Menu>
          <MenuTrigger
            render={<Button variant="ghost" size="icon-sm" />}
            disabled={busy}
            aria-label={t("Actions for {command}", { command: t(row.title) })}
            className="grid size-7 place-items-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground"
          >
            <Icon name="ellipsis" className="size-4" />
          </MenuTrigger>
          <MenuContent align="end">
            {actions.reset && (
              <MenuItem
                disabled={busy}
                onClick={() => void apply(row.id, (current) => resetRow(current, row, context), "save")}
              >
                {t("Reset to default")}
              </MenuItem>
            )}
            {actions.unassign && (
              <MenuItem
                variant="danger"
                disabled={busy}
                onClick={() => void apply(row.id, (current) => unassignRow(current, row, context), "save")}
              >
                {t("Unassign")}
              </MenuItem>
            )}
            {actions.remove && (
              <MenuItem
                variant="danger"
                disabled={busy}
                onClick={() => void apply(row.id, (current) => removeRow(current, row, context), "remove")}
              >
                {t("Remove")}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      </span>
    );
  };

  const keyRow = (row: KeyRow) => {
    const draft = draftOf(row);
    const base = baseline(row);
    const dirty = draft.key !== base.key || draft.when !== base.when;
    return (
      <div
        key={row.id}
        role="group"
        aria-label={t(row.title)}
        data-keybinding-row={row.command}
        data-slot="settings-row"
        className="settings-row group/row"
      >
        <div className="settings-row-main">
          <div className="settings-row-text">
            <div className="settings-row-head">
              <h3 className="settings-row-title flex items-center gap-2" title={row.command}>
                {t(row.title)}
                {row.source === "Custom" && (
                  <Badge size="sm" tone="neutral">
                    {t("Custom")}
                  </Badge>
                )}
              </h3>
            </div>
            <div className="settings-row-description">
              {row.unassigned && !dirty
                ? t("No keyboard shortcut assigned. Click Unassigned to set one.")
                : whenField(row, row.command)}
            </div>
            {problemOf(row, row.command)}
          </div>
          <div className="settings-row-control flex-wrap">
            {rowMenu(row)}
            {keyControl(row, row.command)}
          </div>
        </div>
      </div>
    );
  };

  const newRow = () => (
    <SettingsGroup>
      <div role="group" aria-label={t("New keybinding")} data-slot="settings-row" className="settings-row">
        <div className="settings-row-main">
          <div className="settings-row-text">
            <div className="settings-row-head">
              <h3 className="settings-row-title">{t("New keybinding")}</h3>
            </div>
            <div className="settings-row-description">{whenField(null, newCommand)}</div>
            {problemOf(null, newCommand)}
          </div>
          <div className="settings-row-control flex-wrap">
            <ComboboxRoot
              label={t("Command")}
              options={COMMAND_OPTIONS.map((option) => ({ ...option, label: t(option.label) }))}
              value={newCommand}
              onValueChange={(value) => setNewCommand(value as CommandId | "")}
              disabled={readOnly}
              className="w-64"
            >
              <ComboboxLabel className="sr-only" />
              <ComboboxControl>
                <ComboboxSearchIcon />
                <ComboboxInput autoFocus placeholder={t("Search")} />
                <ComboboxChevron />
              </ComboboxControl>
              <ComboboxPopup className="w-96 max-w-[80vw]">
                <ComboboxList
                  renderItem={(option, index) => (
                    <ComboboxItem option={option} index={index}>
                      <span className="min-w-0 truncate">{option.label}</span>
                      <span className="flex shrink-0 items-center gap-1">
                        {(shortcuts.get(option.value) ?? []).map((each) => (
                          <span key={each.id} title={each.when || undefined}>
                            <KeyCaps text={each.key} />
                          </span>
                        ))}
                      </span>
                    </ComboboxItem>
                  )}
                />
              </ComboboxPopup>
            </ComboboxRoot>
            {keyControl(null, newCommand)}
            <TooltipRoot>
              <TooltipTrigger>
                <Button
                  size="icon-sm"
                  variant="ghost"
                  disabled={saving === NEW}
                  aria-label={t("Cancel new keybinding")}
                  onClick={cancelNew}
                >
                  <Icon name="close" className="size-3.5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{t("Cancel")}</TooltipContent>
            </TooltipRoot>
          </div>
        </div>
      </div>
    </SettingsGroup>
  );

  return (
    <>
      <SettingsSection id="keybindings" title={t("Keybindings")}>
        <SettingsGroup>
          <div className="settings-keys-bar">
            <div className="group flex min-h-control-md min-w-0 basis-full items-center gap-2 field rounded-control border px-2.5 sm:flex-1 sm:basis-0">
              <Icon name="search" className="size-3.5 flex-none text-muted opacity-80" />
              {/* Text rather than search: a search field clears itself on Escape, even in an input method's composition. */}
              <input
                type="text"
                role="searchbox"
                enterKeyHint="search"
                aria-label={t("Search keybindings")}
                placeholder={t("Search keybindings")}
                value={query}
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => setQuery(event.currentTarget.value)}
                onKeyDown={searchKeys}
                className="w-full min-w-0 border-0 bg-transparent text-sm text-foreground outline-none placeholder:text-muted"
              />
            </div>
            <Button variant="secondary" disabled={readOnly || locked || adding} onClick={() => setAdding(true)}>
              <Icon name="plus" className="size-4" />
              {t("Add keybinding")}
            </Button>
            <TooltipRoot>
              <TooltipTrigger>
                <Button
                  variant="secondary"
                  disabled={legacy || locked}
                  aria-label={t("Open keybindings.json")}
                  onClick={openKeyFileOrWarn}
                >
                  <Icon name="file" className="size-4" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>
                {t("Open keybindings.json")}
                {file?.path && <span className="block break-all opacity-70">{file.path}</span>}
              </TooltipContent>
            </TooltipRoot>
          </div>
        </SettingsGroup>
      </SettingsSection>
      {(legacy || locked) && (
        <p role="status" className="px-3 text-xs text-secondary">
          {locked
            ? t("Environment-wide setting. Select All projects to change it.")
            : t(
                "This version of Agent lists the keybindings here; update it to change them, or edit keybindings.json.",
              )}
        </p>
      )}
      <div inert={locked} className="flex flex-col gap-8">
        <IssuesSection
          issues={state.issues}
          busy={saving !== null || readOnly}
          onRemove={(issue) => void apply(issue.message, (current) => removeIssue(current, issue), "remove")}
        />
        {adding && newRow()}
        {pending ? (
          <KeysSkeleton />
        ) : groups.length === 0 ? (
          <SettingsGroup>
            <p className="px-4 py-12 text-center text-sm text-secondary">{t("No keybindings match your search.")}</p>
          </SettingsGroup>
        ) : (
          groups.map((group) => (
            <SettingsSection key={group.id} id={`keybindings-${group.id}`} title={t(group.title)}>
              <SettingsGroup>{group.rows.map(keyRow)}</SettingsGroup>
            </SettingsSection>
          ))
        )}
        <SettingsSection id="keybindings-compatibility" title={t("Compatibility")}>
          <SettingsGroup>
            <SettingsRow
              id="ade-navigation-keys"
              title={t("Use ADE navigation shortcuts")}
              description={t(
                "Press {keys} with J to search threads, G to choose a workspace, or B to choose a branch. Custom shortcuts take priority.",
                { keys: context.mac ? "⌘⇧" : "Ctrl+Shift" },
              )}
              control={
                <Switch
                  aria-label={t("Use ADE navigation shortcuts")}
                  checked={adeNavigationKeys}
                  disabled={!!saving || !!recording || adding || Object.keys(drafts).length > 0}
                  onCheckedChange={(on) => devicePreferences.set({ adeNavigationKeys: !!on })}
                />
              }
            />
          </SettingsGroup>
          {!broken && !oldAgentReads(state.document) && (
            <p role="status" className="px-3 text-xs text-secondary sm:px-4">
              {t(
                "Agent 0.1.138 and older read only a key or null for each command: while keybindings.json holds rules with conditions, they keep their default keys.",
              )}
            </p>
          )}
        </SettingsSection>
      </div>
    </>
  );
}
