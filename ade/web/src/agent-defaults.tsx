import { SessionBehavior } from "./settings-session-behavior";
import { msg, useTranslation } from "./internationalization";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useId, useRef, useState } from "react";
import type { ProviderRouting, RoutingEdit } from "./bindings";
import { platformContext } from "./keys-context";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ConfirmDialog } from "./tool-settings-layout";
import { ManagedBy } from "./managed-policy";

const key = ["provider-routing"];
const preferences = (change: RoutingEdit | null) => invoke<ProviderRouting>("provider_routing", { change });
const levels = ["off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent"];
const modes = ["ask", "accept edits", "auto", "full access"];
const groups = ["deny", "ask", "allow"];
type Save = (change: RoutingEdit) => Promise<boolean>;

function Choice({
  label,
  value,
  choices,
  disabled,
  select,
  available = choices,
}: {
  label: string;
  value: string;
  choices: string[];
  disabled: boolean;
  select: (value: string) => void;
  available?: string[];
}) {
  return (
    <SelectRoot
      label={label}
      options={choices.map((choice) => ({ label: choice, value: choice, disabled: !available.includes(choice) }))}
      value={value}
      onValueChange={select}
    >
      <SelectLabel className="sr-only" />
      <SelectControl disabled={disabled}>
        <SelectTrigger />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}
function Model({
  title,
  description,
  field,
  value,
  disabled,
  save,
  list,
}: {
  title: string;
  description: string;
  field: string;
  value: string;
  disabled: boolean;
  save: Save;
  list?: string;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState(value);
  const submit = () => {
    if (!disabled && draft.trim() !== value) void save({ type: "preference", key: field, value: draft.trim() });
  };
  return (
    <SettingsRow title={title} description={description}>
      <div className="flex items-center gap-2">
        <Input
          label={title}
          hideLabel
          className="min-w-0 flex-1"
          value={draft}
          list={list}
          placeholder={t("Automatic")}
          disabled={disabled}
          onChange={(event) => setDraft(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              submit();
            }
          }}
        />
        <Button
          size="sm"
          variant="secondary"
          aria-label={"Save " + title}
          disabled={disabled || draft.trim() === value || (field === "model" && !draft.trim())}
          onClick={submit}
        >
          {t("Save")}
        </Button>
      </div>
    </SettingsRow>
  );
}

function Rules({ data, save, disabled }: { data: ProviderRouting; save: Save; disabled: boolean }) {
  const t = useTranslation();
  const [group, select] = useState("deny");
  const [rule, edit] = useState("");
  const [remove, confirm] = useState<{ rule: string; group: string }>();
  return (
    <>
      <SettingsRow
        title="Permission rules"
        description="Deny takes priority in every mode. Ask overrides saved approvals in ask and auto modes. Allow never covers combined shell commands, substitutions or redirects."
      >
        <div className="flex flex-col gap-2">
          {groups.flatMap((group) =>
            (data.rules[group] ?? []).map((rule, index) => (
              <div className="flex items-center gap-2" key={group + index}>
                <span className="text-secondary">{group}</span>
                <code className="min-w-0 flex-1 break-all">{rule}</code>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={disabled}
                  aria-label={"Remove " + group + " " + rule}
                  onClick={() => confirm({ group, rule })}
                >
                  {t("Remove")}
                </Button>
              </div>
            )),
          )}
          {data.hidden_rules && <p>Some rules contain private values. Edit those in the CLI settings file.</p>}
          <div className="flex flex-wrap items-center gap-2">
            <Choice label="Rule action" choices={groups} value={group} select={select} disabled={disabled} />
            <Input
              className="min-w-36 flex-1"
              label="Tool rule"
              hideLabel
              placeholder="Bash(cargo test*)"
              value={rule}
              disabled={disabled}
              onChange={(event) => edit(event.currentTarget.value)}
            />
            <Button
              size="sm"
              variant="secondary"
              disabled={disabled || !rule.trim()}
              onClick={async () => {
                if (await save({ type: "rule", group, rule: rule.trim(), remove: false })) edit("");
              }}
            >
              {t("Add")} {group} rule
            </Button>
          </div>
        </div>
      </SettingsRow>
      {remove && (
        <ConfirmDialog
          title={"Remove " + remove.group + " rule?"}
          description={remove.rule}
          confirmLabel="Remove rule"
          danger
          onClose={() => confirm(undefined)}
          onConfirm={() => save({ type: "rule", ...remove, remove: true })}
        />
      )}
    </>
  );
}

const isolations = {
  off: msg("Off"),
  "workspace-write": msg("Write in the project only"),
  "read-only": msg("Read only"),
};

/** The CLI's `/sandbox`: the operating system keeps the agent's shell commands inside. */
function Sandbox({ data, save, disabled }: { data: ProviderRouting; save: Save; disabled: boolean }) {
  const t = useTranslation();
  const [draft, edit] = useState("");
  const { mode, network, allow_write: folders, supported } = data.sandbox;
  const on = mode !== "off";
  const add = async () => {
    if (await save({ type: "sandbox_path", path: draft.trim(), remove: false })) edit("");
  };
  return (
    <>
      <SettingsRow
        title={t("Shell sandbox")}
        description={
          supported
            ? t(
                "macOS Seatbelt or bubblewrap on Linux limits what shell commands can write. The project's .git stays read-only. Without a working sandbox the commands are refused.",
              )
            : t("Not available on Windows. While a mode is on, the agent's shell commands are refused.")
        }
        control={
          <SelectRoot
            label={t("Shell sandbox")}
            options={Object.entries(isolations).map(([value, label]) => ({
              value,
              label: t(label),
              disabled: !supported && value !== "off",
            }))}
            value={mode}
            onValueChange={(mode) => void save({ type: "sandbox", mode, network: null })}
          >
            <SelectLabel className="sr-only" />
            <SelectControl disabled={disabled || (!supported && !on)}>
              <SelectTrigger />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
        }
      />
      <SettingsRow
        title={t("Network in the sandbox")}
        description={t("Opens or blocks every host. Blocked commands cannot download packages or call any server.")}
        control={
          <Switch
            aria-label={t("Network in the sandbox")}
            disabled={disabled || !on}
            checked={network}
            onCheckedChange={(network) => void save({ type: "sandbox", mode: null, network })}
          />
        }
      />
      {mode === "workspace-write" && (
        <SettingsRow
          title={t("Other folders the sandbox may write")}
          description={t("Besides the project, the temporary folder and Agent's cache.")}
        >
          <div className="flex flex-col gap-2">
            {folders.map((path) => (
              <div className="flex items-center gap-2" key={path}>
                <code className="min-w-0 flex-1 break-all">{path}</code>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={disabled}
                  aria-label={t("Remove {path}", { path })}
                  onClick={() => void save({ type: "sandbox_path", path, remove: true })}
                >
                  {t("Remove")}
                </Button>
              </div>
            ))}
            <form
              className="flex items-center gap-2"
              onSubmit={(event) => {
                event.preventDefault();
                if (!disabled && draft.trim()) void add();
              }}
            >
              <Input
                className="min-w-36 flex-1"
                label={t("Folder the sandbox may write")}
                hideLabel
                placeholder="~/shared"
                value={draft}
                disabled={disabled}
                onChange={(event) => edit(event.currentTarget.value)}
              />
              <Button type="submit" size="sm" variant="secondary" disabled={disabled || !draft.trim()}>
                {t("Add folder")}
              </Button>
            </form>
          </div>
        </SettingsRow>
      )}
    </>
  );
}

export function AgentDefaults({
  area,
  locked = false,
}: {
  area: "appearance" | "providers" | "tools" | "chat" | "general" | "labs";
  locked?: boolean;
}) {
  const client = useQueryClient();
  const t = useTranslation();
  const list = useId();
  const view = useQuery({
    queryKey: key,
    queryFn: () => preferences(null),
    retry: false,
    enabled: platformContext().isDesktop,
  });
  const [pending, busy] = useState(false);
  const writing = useRef(false);
  const [error, warn] = useState("");
  const [review, confirm] = useState(false);
  const data = view.data;
  if (!data || !data.efforts) return null;
  const disabled = locked || pending || data.managed;
  const save: Save = async (change) => {
    if (disabled || writing.current) return false;
    writing.current = true;
    busy(true);
    warn("");
    try {
      await client.cancelQueries({ queryKey: key });
      client.setQueryData(key, await preferences(change));
      if (change.type === "behavior" && change.key === "context_source")
        void client.invalidateQueries({ queryKey: ["tool-settings"] });
      return true;
    } catch (error) {
      warn(t(String(error)));
      return false;
    } finally {
      writing.current = false;
      busy(false);
    }
  };
  const set = (key: string, value: string) => save({ type: "preference", key, value });
  const model = (
    field: "model" | "reviewer_model" | "small_model" | "image_model",
    title: string,
    description: string,
  ) => {
    const pinned = field === "model" && data.default_model;
    const value = pinned || data[field];
    return (
      <Model
        key={field + value}
        title={title}
        description={pinned ? "Pinned by default_model in your CLI settings." : description}
        value={value}
        field={field}
        disabled={disabled || !!pinned}
        save={save}
        list={field === "image_model" ? undefined : list}
      />
    );
  };
  const title = {
    appearance: null,
    general: null,
    labs: null,
    providers: "Models and generation",
    tools: "Agent permissions",
    chat: "Reasoning effort",
  }[area];
  const requested = data.default_thinking || data.thinking;
  const effective =
    data.efforts.filter((item) => levels.indexOf(item) <= levels.indexOf(requested)).at(-1) ?? data.efforts[0]!;
  return (
    <>
      {title && (
        <SettingsSection
          id={"agent-defaults-" + area}
          title={t(title)}
          description={data.managed ? <ManagedBy /> : t("Applies to new Agent sessions on this device.")}
        >
          <datalist id={list}>
            {[...new Set(data.models.map((key) => key.slice(key.indexOf("/") + 1)))].map((id) => (
              <option key={id} value={id} />
            ))}
          </datalist>
          <SettingsGroup>
            {area === "providers" && (
              <>
                {model("model", "Default model", "A trusted project can override the model for its sessions.")}
                {model(
                  "small_model",
                  "Small model",
                  "Leave empty for the provider’s small model, used for titles, video descriptions and compaction.",
                )}
                {model(
                  "image_model",
                  "Image model",
                  "ImageGenerate uses your ChatGPT login. Leave empty for gpt-image-2.",
                )}
                <SettingsRow
                  title="Generation speed"
                  description="Faster tiers cost more. Anthropic uses fast for both faster tiers. Unsupported models keep standard speed."
                  control={
                    <Choice
                      label="Generation speed"
                      choices={["standard", "fast", "ultrafast"]}
                      value={data.speed}
                      disabled={disabled}
                      select={(v) => void set("speed", v)}
                    />
                  }
                />
                <SettingsRow
                  title="Prompt cache lifetime"
                  description="Anthropic charges more for one-hour writes and keeps the cache through longer breaks."
                  control={
                    <Choice
                      label="Prompt cache lifetime"
                      choices={["5m", "1h"]}
                      value={data.cache_ttl}
                      disabled={disabled}
                      select={(v) => void set("cache_ttl", v)}
                    />
                  }
                />
                <SettingsRow
                  title="Message threads"
                  description="Anthropic keeps the conversation and receives only new messages. Headroom and ANTHROPIC_BASE_URL disable this."
                  control={
                    <Switch
                      aria-label="Message threads"
                      disabled={disabled}
                      checked={data.message_threads}
                      onCheckedChange={(enabled) => void save({ type: "message_threads", enabled })}
                    />
                  }
                />
              </>
            )}
            {area === "chat" && (
              <SettingsRow
                title="Thinking"
                description={
                  (data.default_thinking ? "Pinned by default_thinking. " : "") +
                  "Available levels depend on " +
                  (data.default_model || data.model) +
                  "."
                }
                control={
                  <Choice
                    label="Thinking"
                    choices={levels}
                    available={data.efforts}
                    value={effective}
                    disabled={disabled || !!data.default_thinking}
                    select={(v) => void set("thinking", v)}
                  />
                }
              />
            )}
            {area === "tools" && (
              <>
                <SettingsRow
                  title="Permission mode"
                  description="Ask before tool calls, accept workspace edits, use an automatic reviewer or run without approval. Projects cannot change this mode."
                  control={
                    <Choice
                      label="Permission mode"
                      choices={modes}
                      value={data.permission_mode}
                      disabled={disabled}
                      select={(v) => (v === "full access" ? confirm(true) : void set("permission_mode", v))}
                    />
                  }
                />
                {review && (
                  <ConfirmDialog
                    title={t("Allow full access?")}
                    description="New Agent sessions can run commands and edit files without asking. Deny rules still apply."
                    confirmLabel={t("Allow full access")}
                    danger
                    onClose={() => confirm(false)}
                    onConfirm={() => set("permission_mode", "full access")}
                  />
                )}
                {model("reviewer_model", "Reviewer model", "Auto mode uses the small model when this is empty.")}
                <Rules save={save} disabled={disabled} data={data} />
                <Sandbox save={save} disabled={disabled} data={data} />
              </>
            )}
          </SettingsGroup>
        </SettingsSection>
      )}
      {area !== "providers" && <SessionBehavior area={area} data={data} disabled={disabled} save={save} />}
      {data.managed && !title && (
        <p className="settings-block">
          <ManagedBy />
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}
    </>
  );
}
