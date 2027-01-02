// The keys of settings.json as rows: each one written to this device's settings.json, to a project's override or to
// the computers the page edits, with where its value comes from behind a layers button and a reset while it is set at
// this scope. `KeyRow` draws one key where its section wants it, in the words of settings-keys.ts; `GeneratedFields`
// draws what is left, such as a key the schema gained since. A key the policy locks is drawn disabled. The
// environment's values arrive masked and are typed blind. Also the MCP servers of settings.json.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { createContext, use, useId, useState, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { msg, useTranslation } from "./internationalization";
import { PanelText } from "./panel-text";
import type { SettingField, SettingsView } from "./ipc";
import { hostValues, type HostField } from "./settings-hosts";
import { fieldInheritance, type FieldInheritance } from "./settings-inheritance";
import { flipped, isPlacedField, keyWords } from "./settings-keys";
import {
  AdvancedSettings,
  SettingResetButton,
  SettingsGroup,
  SettingsLockContext,
  SettingsRow,
} from "./settings-layout";
import { HostLayers } from "./settings-host-layers";
import { SettingInheritance } from "./settings-scope";
import { fieldAnchor, isAdvancedField } from "./settings-sections";

/** Why a setting only this device has takes no input at another scope. */
export const DEVICE_ONLY_REASON = msg("Saved on this device. Select All projects to change it.");

export interface SettingKeys {
  readonly scope: "device" | "project";
  /** Every key the scope can write. One read on several computers carries what each of them holds. */
  readonly fields: readonly (SettingField | HostField)[];
  /** At a project's scope: the keys only this device sets, shown and not written. */
  readonly inherited: readonly SettingField[];
  /** The picked project's folder name. */
  readonly projectName?: string;
  /** The same keys read at device scope, under a project's own. */
  readonly device?: readonly SettingField[];
  /** At device scope: the projects whose own settings win, by the key's path as JSON. */
  readonly projects?: ReadonlyMap<string, FieldInheritance["overriddenBy"]>;
  readonly set: (field: SettingField, value: unknown) => void;
  readonly type: (field: SettingField, typed: string) => Promise<boolean>;
  /** Drops the projects' own values of a key. */
  readonly resetOverride: (field: SettingField) => void;
  /** Shows a key at a project's scope. */
  readonly openProject: (field: SettingField, path?: string) => void;
}

export const SettingKeysContext = createContext<SettingKeys | null>(null);

const named = (path: string) => (field: SettingField) => field.path.join(".") === path;

/** The key `path` at the page's scope; undefined while it is read and where the scope has none. */
export function useSettingKey(path: string): SettingField | HostField | undefined {
  const keys = use(SettingKeysContext);
  return keys?.fields.find(named(path)) ?? keys?.inherited.find(named(path));
}

/** One key's row, or nothing where the scope does not have the key. */
export function KeyRow({
  path,
  status,
  disabled,
}: {
  /** The key's path in settings.json, joined with dots. */
  path: string;
  status?: ReactNode;
  /** A switch another setting leaves without effect. */
  disabled?: boolean;
}) {
  const t = useTranslation();
  const keys = use(SettingKeysContext);
  const field = useSettingKey(path);
  if (!keys || !field) return null;
  const own = keys.fields.includes(field);
  return (
    // A key a project can set takes input there although the rows beside it are this device's.
    <SettingsLockContext value={own ? "" : t(DEVICE_ONLY_REASON)}>
      <GeneratedRow
        // The scope is part of the key: a draft typed at one scope is not the other's.
        key={`${keys.scope}:${keys.projectName ?? ""}:${path}`}
        field={field}
        keys={keys}
        note={status}
        disabled={disabled}
      />
    </SettingsLockContext>
  );
}

/** The keys of `fields` no section draws by hand. Lists and maps fold under Advanced where plain keys lead. */
export function GeneratedFields({ fields }: { fields: readonly SettingField[] }) {
  const shown = fields.filter((field) => !isPlacedField(field));
  if (shown.length === 0) return null;
  const plain = shown.filter((field) => !isAdvancedField(field));
  const advanced = shown.filter(isAdvancedField);
  const fold = plain.length > 0 && advanced.length > 0;
  const row = (field: SettingField) => <KeyRow key={field.path.join(".")} path={field.path.join(".")} />;
  return (
    <SettingsGroup>
      {(fold ? plain : shown).map(row)}
      {fold && (
        <AdvancedSettings targetIds={advanced.map((field) => fieldAnchor(field.path))}>
          {advanced.map(row)}
        </AdvancedSettings>
      )}
    </SettingsGroup>
  );
}

function GeneratedRow({
  field,
  keys,
  note,
  disabled,
}: {
  field: SettingField | HostField;
  keys: SettingKeys;
  note?: ReactNode;
  disabled?: boolean;
}) {
  const t = useTranslation();
  const titleId = useId();
  const statusId = useId();
  const words = keyWords(field.path);
  const title = t(words?.title ?? field.label);
  const description = keys.scope === "project" ? (words?.project ?? words?.description) : words?.description;
  const host = "on" in field ? field : undefined;
  const same = named(field.path.join("."));
  const inheritance = fieldInheritance({
    scope: keys.scope,
    project: keys.projectName,
    field,
    device: keys.device?.find(same),
    projects: keys.projects?.get(JSON.stringify(field.path)) ?? [],
  });
  const set = (value: unknown) => keys.set(field, value);
  const type = (typed: string) => keys.type(field, typed);
  // The value of a list, a map, the environment or a script needs the row's whole width.
  const wide = !!words?.long || field.path[0] === "env" || (isAdvancedField(field) && !words);
  const differs = host && (host.mixed || hostValues(host).some((entry) => entry.overrides));
  const shownStatus = field.locked ? (
    // The policy's marker names the organization and its support page.
    <PanelText text={field.marker} session="" />
  ) : differs ? (
    <HostStatus field={host} />
  ) : (
    note
  );
  const describedBy = shownStatus ? statusId : undefined;
  let control: ReactNode;
  if (field.kind === "choice" || (host?.mixed && field.kind === "switch"))
    control = <KeySelect field={field} mixed={!!host?.mixed} label={title} describedBy={describedBy} set={set} />;
  else if (field.kind === "switch")
    control = (
      <Switch
        aria-label={title}
        aria-describedby={describedBy}
        checked={flipped(field.path, field.value === true)}
        disabled={field.locked || disabled}
        onCheckedChange={(on) => set(flipped(field.path, !!on))}
      />
    );
  else
    control = (
      <TextField
        field={field}
        label={title}
        placeholder={words?.placeholder && t(words.placeholder)}
        long={!!words?.long}
        mixed={host?.mixed}
        describedBy={describedBy}
        set={set}
        type={type}
      />
    );
  return (
    <SettingsRow
      id={fieldAnchor(field.path)}
      title={title}
      titleId={titleId}
      description={description && t(description)}
      status={shownStatus}
      statusId={statusId}
      reset={
        field.set_here && !field.locked ? (
          <SettingResetButton
            // The name leaves the key's label to the description: the label names the key's own control alone.
            label={keys.scope === "project" ? t("Reset to inherited value") : t("Reset to default")}
            describedBy={titleId}
            onReset={() => set(null)}
          />
        ) : undefined
      }
      inheritance={
        host ? (
          host.on.length > 1 && (
            <HostLayers field={host} names={words?.choices} describedBy={titleId} apply={(value) => set(value)} />
          )
        ) : (
          <SettingInheritance
            inheritance={inheritance}
            names={words?.choices}
            describedBy={titleId}
            resetOverride={() => keys.resetOverride(field)}
            openProject={(path) => keys.openProject(field, path)}
          />
        )
      }
      quietInheritance={
        host
          ? !host.mixed
          : inheritance.state !== "overridden" &&
            inheritance.state !== "locked" &&
            inheritance.overriddenBy.length === 0
      }
      control={wide ? undefined : control}
    >
      {wide ? control : undefined}
    </SettingsRow>
  );
}

/** What each computer holds of a key they do not agree on, or that a project's own settings change on one. */
function HostStatus({ field }: { field: HostField }) {
  const t = useTranslation();
  return (
    <span className="settings-hosts-values">
      {field.mixed && <strong>{t("Mixed")}</strong>}
      {hostValues(field).map((entry) => (
        <span key={entry.name}>
          {entry.overrides
            ? t("{computer}: {value}, set for this project", { computer: entry.name, value: entry.value })
            : t("{computer}: {value}", { computer: entry.name, value: entry.value })}
        </span>
      ))}
    </span>
  );
}

/** A choice, or a switch the computers hold different values of: nothing is chosen until one is chosen for all. */
function KeySelect({
  field,
  mixed,
  label,
  describedBy,
  set,
}: {
  field: SettingField;
  mixed: boolean;
  label: string;
  describedBy?: string;
  set: (value: unknown) => void;
}) {
  const t = useTranslation();
  const words = keyWords(field.path);
  const names = words?.choices;
  const options =
    field.kind === "switch"
      ? [
          { value: "true", label: t("On") },
          { value: "false", label: t("Off") },
        ]
      : field.choices.map((choice) => ({ value: choice, label: names?.[choice] ? t(names[choice]) : choice }));
  return (
    <ChoiceSelect
      label={label}
      describedBy={describedBy}
      className={words?.width}
      value={mixed ? "" : String(field.value ?? "")}
      disabled={field.locked}
      options={mixed ? [{ value: "", label: t("Mixed"), disabled: true }, ...options] : options}
      onChange={(value) => set(field.kind === "switch" ? flipped(field.path, value === "true") : value)}
    />
  );
}

/** A number or text key: written when the field is left or Enter is pressed, so each keystroke is not a write. */
function TextField({
  field,
  label,
  placeholder,
  long,
  mixed = false,
  describedBy,
  set,
  type,
}: {
  field: SettingField;
  label: string;
  placeholder?: string;
  long: boolean;
  /** The computers hold different values: the field is empty and says so. */
  mixed?: boolean;
  describedBy?: string;
  set: (value: unknown) => void;
  type: (typed: string) => Promise<boolean>;
}) {
  const t = useTranslation();
  const number = field.kind === "number" || field.kind === "whole";
  const environment = field.path[0] === "env";
  const stored = mixed ? "" : number ? (field.set_here ? String(field.value) : "") : field.own;
  const [draft, setDraft] = useState(stored);
  // A reset or a write elsewhere changes what is stored; the field shows it.
  const [seen, setSeen] = useState(stored);
  if (seen !== stored) {
    setSeen(stored);
    setDraft(stored);
  }
  const save = () => {
    if (draft === stored) return;
    if (!number) {
      void type(draft).then((written) => {
        // Changing a value need not change its mask. Do not retain the clear text
        // or reset a newer edit while the previous write was in flight.
        if (written && environment) setDraft((current) => (current === draft ? stored : current));
      });
      return;
    }
    if (!draft.trim()) return set(null);
    const parsed = Number(draft);
    if (Number.isNaN(parsed) || parsed < 0) return setDraft(stored);
    set(field.kind === "whole" ? Math.round(parsed) : parsed);
  };
  if (long)
    return (
      <textarea
        className="settings-textarea"
        aria-label={label}
        aria-describedby={describedBy}
        spellCheck={false}
        placeholder={mixed ? t("Mixed") : placeholder}
        value={draft}
        disabled={field.locked}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.key === "Escape" && draft !== stored) {
            event.preventDefault();
            event.stopPropagation();
            setDraft(stored);
          }
        }}
      />
    );
  return (
    <div className={number ? "settings-field-number" : "settings-field-text"}>
      <Input
        label={label}
        hideLabel
        aria-describedby={describedBy}
        type={environment && draft !== stored ? "password" : "text"}
        autoComplete={environment ? "off" : undefined}
        spellCheck={environment ? false : undefined}
        inputMode={number ? "decimal" : undefined}
        placeholder={mixed ? t("Mixed") : number ? String(field.value) : placeholder}
        value={draft}
        disabled={field.locked}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing || event.keyCode === 229) return;
          if (event.key === "Enter") event.currentTarget.blur();
          if (event.key === "Escape" && draft !== stored) {
            // An unhandled Escape closes Settings; a draft is dropped first, and the blur that follows saves nothing.
            event.preventDefault();
            event.stopPropagation();
            setDraft(stored);
          }
        }}
      />
    </div>
  );
}

/** The MCP servers every session gets in `session/new`: a command line, or an http URL. */
export function McpServers({
  servers,
  locked = "",
  add,
  remove,
}: {
  servers: SettingsView["mcp_servers"];
  /** Why they cannot be changed; empty when they can. */
  locked?: string;
  add: (name: string, target: string) => Promise<boolean>;
  remove: (at: number) => void;
}) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  return (
    <SettingsRow
      title={t("MCP servers in settings.json")}
      description={t("Every thread Agent starts gets these servers.")}
    >
      <ul aria-label={t("MCP servers")} className="settings-servers">
        {servers.map((server, at) => (
          <li key={server.name} aria-label={server.name}>
            <span>{server.name}</span>
            <span>{server.target}</span>
            <Button variant="ghost" size="sm" disabled={!!locked} onClick={() => remove(at)}>
              {t("Remove")}
            </Button>
          </li>
        ))}
      </ul>
      {locked && <p className="settings-waiting">{locked}</p>}
      <form
        className="settings-server-form"
        onSubmit={(event) => {
          event.preventDefault();
          void add(name, target).then((written) => {
            if (!written) return;
            setName("");
            setTarget("");
          });
        }}
      >
        <Input label={t("Name")} value={name} onChange={(event) => setName(event.target.value)} />
        <Input
          label={t("Command and arguments, or an http URL")}
          value={target}
          onChange={(event) => setTarget(event.target.value)}
        />
        <Button type="submit" variant="secondary" disabled={!!locked}>
          {t("Add server")}
        </Button>
      </form>
    </SettingsRow>
  );
}
