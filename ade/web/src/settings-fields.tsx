// The keys of a generated page as rows: each one written to this device's settings.json or the chat project's
// override, marked with where its value comes from, with a reset while it is set at this scope. A key the policy
// locks is drawn disabled. The environment's values arrive masked and are typed blind, as before.
// Also the list the page had: the MCP servers.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import {
  SelectControl,
  SelectDescription,
  SelectLabel,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
} from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useId, useState, type ReactNode } from "react";
import { msg, useTranslation } from "./internationalization";
import { PanelText } from "./panel-text";
import type { SettingField, SettingsView } from "./ipc";
import { hostValues, type HostField } from "./settings-hosts";
import { displayValue, fieldInheritance, type FieldInheritance } from "./settings-inheritance";
import { AdvancedSettings, SettingResetButton, SettingsGroup, SettingsRow } from "./settings-layout";
import { SettingInheritance } from "./settings-scope";
import { fieldAnchor, isAdvancedField, isReplacedField } from "./settings-sections";

export interface GeneratedFieldsProps {
  readonly fields: readonly SettingField[];
  readonly scope: "device" | "project";
  /** The chat project's folder name, when it has a project. */
  readonly projectName?: string;
  /** The same keys read at device scope, under a project's own. */
  readonly device?: readonly SettingField[];
  /** The same keys read for the chat's project, while the page shows this device. */
  readonly projects?: ReadonlyMap<string, FieldInheritance["overriddenBy"]>;
  readonly overrides?: readonly SettingField[];
  readonly set: (field: SettingField, value: unknown) => void;
  readonly type: (field: SettingField, typed: string) => Promise<boolean>;
  /** Drops the project's own value of a key. */
  readonly resetOverride: (field: SettingField) => void;
  /** Shows a key at the project's scope. */
  readonly openProject: (field: SettingField, path?: string) => void;
}

export interface HostFieldsProps {
  readonly fields: readonly HostField[];
  /** The scope is a project's: a value set there can go back to what its computer says. */
  readonly project: boolean;
  readonly set: (field: HostField, value: unknown) => void;
  readonly type: (field: HostField, typed: string) => Promise<boolean>;
}

const NO_CHAIN = { resetOverride: () => undefined, openProject: () => undefined };

/** The rows of a page read on other computers, every key they answered with: no page of theirs draws one apart. */
export function HostFields({ fields, project, set, type }: HostFieldsProps) {
  if (fields.length === 0) return null;
  return (
    <SettingsGroup>
      {fields.map((field) => (
        <GeneratedRow
          key={field.path.join(".")}
          field={field}
          host={field}
          scope={project ? "project" : "device"}
          set={(value) => set(field, value)}
          type={(typed) => type(field, typed)}
          {...NO_CHAIN}
        />
      ))}
    </SettingsGroup>
  );
}

const samePath = (path: readonly string[]) => (field: SettingField) => field.path.join("\n") === path.join("\n");

/** The rows of a generated page. Lists and maps a menu elsewhere edits fold under Advanced where plain keys lead. */
export function GeneratedFields(props: GeneratedFieldsProps) {
  const shown = props.fields.filter((field) => !isReplacedField(field));
  if (shown.length === 0) return null;
  const plain = shown.filter((field) => !isAdvancedField(field));
  const advanced = shown.filter(isAdvancedField);
  const fold = plain.length > 0 && advanced.length > 0;
  const row = (field: SettingField) => (
    <GeneratedRow
      // The scope is part of the key: a draft typed at one scope is not the other's.
      key={`${props.scope}:${field.path.join(".")}`}
      field={field}
      scope={props.scope}
      projectName={props.projectName}
      device={props.device?.find(samePath(field.path))}
      projects={props.projects?.get(JSON.stringify(field.path))}
      override={props.overrides?.find(samePath(field.path))}
      set={(value) => props.set(field, value)}
      type={(typed) => props.type(field, typed)}
      resetOverride={() => props.resetOverride(field)}
      openProject={(path) => props.openProject(field, path)}
    />
  );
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

/** T3 Code's words for a key, in place of its name: the title, and what it does at each scope. */
const WORDS: Partial<Record<string, { title: string; device: string; project: string }>> = {
  enableAgentBrowserAccess: {
    title: msg("Agent browser access"),
    device: msg("Allow agents to use the shared browser. Projects can override it."),
    project: msg("Allow agents in this project to use the shared browser. Applies when the agent session next starts."),
  },
};

function GeneratedRow({
  field,
  host,
  scope,
  projectName,
  device,
  override,
  projects,
  set,
  type,
  resetOverride,
  openProject,
}: {
  field: SettingField;
  /** The key as other computers hold it: their own words say where it comes from, not this device's chain. */
  host?: HostField;
  scope: "device" | "project";
  projectName?: string;
  device?: SettingField;
  override?: SettingField;
  projects?: FieldInheritance["overriddenBy"];
  set: (value: unknown) => void;
  type: (typed: string) => Promise<boolean>;
  resetOverride: () => void;
  openProject: (path?: string) => void;
}) {
  const t = useTranslation();
  const words = WORDS[field.path.join(".")];
  const title = words ? t(words.title) : field.label;
  const titleId = useId();
  const statusId = useId();
  const inheritance = fieldInheritance({ scope, project: projectName, field, device, override, projects });
  // The value of a list, a map or the environment needs the row's whole width.
  const wide = field.path[0] === "defaultProjectScripts" || field.path[0] === "env" || isAdvancedField(field);
  let control: ReactNode;
  if (host?.mixed && (field.kind === "switch" || field.kind === "choice"))
    control = <MixedSelect field={field} label={title} describedBy={statusId} set={set} />;
  else if (field.kind === "switch")
    control = (
      <Switch
        aria-label={title}
        aria-describedby={statusId}
        checked={field.value === true}
        disabled={field.locked}
        onCheckedChange={(on) => set(on)}
      />
    );
  else if (field.kind === "choice")
    control = (
      <SelectRoot
        label={field.label}
        description={field.marker}
        options={field.choices.map((choice) => ({ value: choice, label: choice }))}
        value={typeof field.value === "string" ? field.value : ""}
        onValueChange={(choice) => set(choice)}
      >
        <SelectLabel className="sr-only" />
        <SelectControl disabled={field.locked}>
          <SelectTrigger />
          <SelectPopup />
        </SelectControl>
        {/* The row shows the source under its title; the trigger is described by this copy of it. */}
        <SelectDescription className="sr-only" />
      </SelectRoot>
    );
  else control = <TextField field={field} mixed={host?.mixed} describedBy={statusId} set={set} type={type} />;
  let status: ReactNode = field.locked ? <PanelText text={field.marker} session="" /> : field.marker;
  if (host) status = host.on.length > 1 ? <HostStatus field={host} /> : field.marker;
  return (
    <SettingsRow
      id={fieldAnchor(field.path)}
      title={title}
      titleId={titleId}
      description={words && t(words[scope])}
      // The policy's marker names the organization and its support page.
      status={status}
      statusId={statusId}
      reset={
        field.set_here && !field.locked ? (
          <SettingResetButton
            // The name leaves the key's label to the description: the label names the key's own control alone.
            label={scope === "project" ? t("Reset to inherited value") : t("Reset to default")}
            describedBy={titleId}
            onReset={() => set(null)}
          />
        ) : undefined
      }
      inheritance={
        host ? undefined : (
          <SettingInheritance
            inheritance={inheritance}
            describedBy={titleId}
            resetOverride={resetOverride}
            openProject={openProject}
          />
        )
      }
      quietInheritance={
        inheritance.state !== "overridden" && inheritance.state !== "locked" && inheritance.overriddenBy.length === 0
      }
      control={wide ? undefined : control}
    >
      {field.path[0] === "defaultProjectScripts" && (
        <p className="text-sm text-secondary">
          Set up to 50 actions as a JSON array. Project actions here override device defaults, then t3.json. Leave empty
          to inherit or enter [] to disable inherited scripts. Automatic setup needs Full access and approval.
        </p>
      )}
      {field.path.join(".") === "worktree.branchNamingMode" && (
        <p className="text-sm text-secondary">
          {t(
            "Manual keeps the original branch. Static uses up to five words from the first request with the branch name prefix (default t3). Semantic asks the model for a matching prefix. Custom uses your instructions. Both can cost an extra model call and fall back to Static.",
          )}{" "}
          {t(
            "Automatic names can expose request text in Git. They apply after the first successful turn in a new, unpushed local worktree. Private chats are excluded. Only your settings can enable this.",
          )}
        </p>
      )}
      {wide ? control : undefined}
    </SettingsRow>
  );
}

/** What each computer holds of a key: one line while they agree, and one for each where they differ or override. */
function HostStatus({ field }: { field: HostField }) {
  const t = useTranslation();
  const values = hostValues(field);
  if (!field.mixed && !values.some((entry) => entry.overrides)) {
    // A text field shows only what the scope itself sets, and not even that when one of the computers does not.
    const value = field.kind === "text" && !field.own ? displayValue(field) : "";
    return <>{value ? t("{value}, the same on each computer", { value }) : t("The same on each computer")}</>;
  }
  return (
    <span className="settings-hosts-values">
      {field.mixed && <strong>{t("Mixed")}</strong>}
      {values.map((entry) => (
        <span key={entry.name}>
          {entry.overrides
            ? t("{computer}: {value}, set for this project", { computer: entry.name, value: entry.value })
            : t("{computer}: {value}", { computer: entry.name, value: entry.value })}
        </span>
      ))}
    </span>
  );
}

/** A switch or a choice the computers hold different values of: nothing is chosen until one is chosen for all. */
function MixedSelect({
  field,
  label,
  describedBy,
  set,
}: {
  field: SettingField;
  label: string;
  describedBy: string;
  set: (value: unknown) => void;
}) {
  const t = useTranslation();
  const options =
    field.kind === "switch"
      ? [
          { value: "true", label: t("On") },
          { value: "false", label: t("Off") },
        ]
      : field.choices.map((choice) => ({ value: choice, label: choice }));
  return (
    <select
      className="sb-input"
      aria-label={label}
      aria-describedby={describedBy}
      value=""
      disabled={field.locked}
      onChange={({ target: { value } }) => set(field.kind === "switch" ? value === "true" : value)}
    >
      <option value="" disabled>
        {t("Mixed")}
      </option>
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  );
}

/** A number or text key: written when the field is left or Enter is pressed, so each keystroke is not a write. */
function TextField({
  field,
  mixed = false,
  describedBy,
  set,
  type,
}: {
  field: SettingField;
  /** The computers hold different values: the field is empty and says so. */
  mixed?: boolean;
  describedBy: string;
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
  if (field.path[0] === "defaultProjectScripts")
    return (
      <textarea
        className="min-h-24 w-full rounded-md border border-border p-2 font-mono text-xs"
        aria-label={field.label}
        aria-describedby={describedBy}
        spellCheck={false}
        placeholder={mixed ? t("Mixed") : '[{"name":"Build","command":"bun run build","icon":"build"}]'}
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
        label={field.label}
        hideLabel
        aria-describedby={describedBy}
        type={environment && draft !== stored ? "password" : "text"}
        autoComplete={environment ? "off" : undefined}
        spellCheck={environment ? false : undefined}
        inputMode={number ? "decimal" : undefined}
        placeholder={mixed ? t("Mixed") : number ? String(field.value) : undefined}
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
    <SettingsGroup>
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
    </SettingsGroup>
  );
}
