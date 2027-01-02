import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState, type ReactNode } from "react";
import type { ProviderRouting, RoutingEdit } from "./bindings";
import { choiceName } from "./cli-choices";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ConfirmDialog } from "./tool-settings-layout";
import { ManagedBy } from "./managed-policy";

const key = ["provider-routing"];
const preferences = (change: RoutingEdit | null) => invoke<ProviderRouting>("provider_routing", { change });
export type Save = (field: string, value: string | null) => Promise<boolean>;
type Group = "prune_sessions" | "accounts" | "subagents" | "headroom_env";

export function Field({
  field,
  name,
  description,
  value,
  disabled,
  save,
  kind,
}: {
  field: string;
  name: string;
  description: string;
  value: string;
  disabled: boolean;
  save: Save;
  kind: "count" | "limit" | "percent" | "model";
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState(value);
  const number = /^\d{1,20}$/.test(draft) && BigInt(draft) <= 18446744073709551615n;
  const valid =
    kind === "model" ||
    (kind === "limit" && draft === "unlimited") ||
    (number && (kind === "percent" ? Number(draft) <= 100 : Number(draft) > 0));
  const changed = draft.trim() !== value;
  return (
    <SettingsRow title={name} description={description}>
      <form
        className="flex items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (!disabled && valid && changed) void save(field, draft.trim());
        }}
      >
        <Input
          hideLabel
          label={name}
          value={draft}
          inputMode={kind === "percent" || kind === "count" ? "numeric" : "text"}
          aria-invalid={!valid}
          className="min-w-0 flex-1"
          disabled={disabled}
          onChange={(e) => setDraft(e.currentTarget.value)}
        />
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          disabled={!valid || !changed || disabled}
          aria-label={t("Save {setting}", { setting: name })}
        >
          {t("Save")}
        </Button>
      </form>
    </SettingsRow>
  );
}

function Environment({ names, disabled, save }: { names: string[]; disabled: boolean; save: Save }) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const valid = /^HEADROOM_[A-Z0-9_]+$/.test(name) && !["HEADROOM_PORT", "HEADROOM_HOST"].includes(name);
  const submit = async () => {
    if (valid && !disabled && (await save(name, value))) {
      setValue("");
      setName("");
    }
  };
  return (
    <SettingsRow
      title={t("Headroom environment")}
      description={t(
        "At startup the CLI reinstalls the service if values differ. Removing a name here does not unset it in the service. HEADROOM_TOOL_SEARCH defaults to 0.",
      )}
    >
      <form
        className="flex flex-col gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <Input
          label={t("Variable name")}
          placeholder="HEADROOM_TOOL_SEARCH"
          value={name}
          disabled={disabled}
          aria-invalid={!!name && !valid}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <Input
          label={t("New variable value")}
          type="password"
          autoComplete="new-password"
          value={value}
          disabled={disabled}
          onChange={(e) => setValue(e.currentTarget.value)}
        />
        <Button type="submit" size="sm" variant="secondary" disabled={!valid || disabled}>
          {names.includes(name) ? t("Replace variable") : t("Add variable")}
        </Button>
      </form>
      {names.map((entry) => (
        <div key={entry} className="flex items-center justify-between gap-2">
          <code className="break-all">{entry}</code>
          <Button
            size="sm"
            variant="ghost"
            aria-label={t("Remove variable {name}", { name: entry })}
            disabled={disabled}
            onClick={() => void save(entry, null)}
          >
            {t("Remove")}
          </Button>
        </div>
      ))}
    </SettingsRow>
  );
}

/** One group of the CLI's limits and its writer. Writes run one after another, so none made during another is lost. */
export function useSessionLimits(group: Group, locked: boolean) {
  const t = useTranslation();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: key,
    queryFn: () => preferences(null),
    retry: false,
    enabled: platformContext().isDesktop,
  });
  const [error, warn] = useState("");
  const [pending, busy] = useState(false);
  const last = useRef<Promise<unknown>>(Promise.resolve());
  const managed = !!query.data && (query.data.managed || query.data.locked.includes(group));
  const fixed = locked || managed;
  const write: Save = async (field, value) => {
    busy(true);
    warn("");
    try {
      await client.cancelQueries({ queryKey: key });
      client.setQueryData(key, await preferences({ type: "limit", key: group, field, value }));
      return true;
    } catch (reason) {
      warn(t(String(reason)));
      return false;
    } finally {
      busy(false);
    }
  };
  const save: Save = (field, value) => {
    if (fixed) return Promise.resolve(false);
    const saved = last.current.then(() => write(field, value));
    last.current = saved;
    return saved;
  };
  return { data: query.data?.limits, managed, fixed, disabled: fixed || pending, error, save };
}

export function SessionLimits({ group, locked = false }: { group: Group; locked?: boolean }) {
  const t = useTranslation();
  const { data, managed, disabled, error, save } = useSessionLimits(group, locked);
  const [period, confirm] = useState<string>();
  if (!data) return null;
  const section = (title: string, rows: ReactNode) => (
    <SettingsSection
      id={"agent-" + group}
      title={title}
      description={
        <>
          {t("Applies to new Agent sessions on this device.")}
          {managed && <ManagedBy />}
        </>
      }
    >
      <SettingsGroup>{rows}</SettingsGroup>
      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}
    </SettingsSection>
  );
  const field = (
    id: "concurrency" | "max_running" | "max_sessions" | "model" | "fallback_model",
    name: string,
    description: string,
    kind: "count" | "limit" | "model",
  ) => (
    <Field
      key={id + data[id]}
      field={id}
      name={name}
      description={description}
      kind={kind}
      value={data[id]}
      disabled={disabled}
      save={save}
    />
  );
  const choice = (
    name: string,
    description: string,
    value: string,
    values: string[],
    choose: (v: string) => void,
    labels?: string[],
  ) => (
    <SettingsRow
      key={name}
      title={name}
      description={description}
      control={
        <SelectRoot
          label={name}
          options={values.map((v, i) => ({ value: v, label: labels?.[i] ?? choiceName(v, t) }))}
          value={value}
          onValueChange={choose}
        >
          <SelectLabel className="sr-only" />
          <SelectControl disabled={disabled}>
            <SelectTrigger />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
      }
    />
  );
  switch (group) {
    case "prune_sessions":
      return section(
        t("Saved CLI sessions"),
        <>
          {choice(
            t("Delete inactive sessions after"),
            t("The CLI deletes old saved sessions at startup. Open sessions are kept."),
            data.prune_sessions,
            ["never", "24h", "3d", "7d", "14d", "30d"],
            (value) => (value === "never" ? void save("", value) : confirm(value)),
          )}
          {period && (
            <ConfirmDialog
              title={t("Enable automatic deletion?")}
              description={t(
                "Starting the CLI will permanently delete closed sessions untouched for {period}, including their saved files.",
                { period },
              )}
              confirmLabel={t("Enable deletion")}
              danger
              onConfirm={() => save("", period)}
              onClose={() => confirm(undefined)}
            >
              {error && <p role="alert">{error}</p>}
            </ConfirmDialog>
          )}
        </>,
      );
    case "subagents":
      return section(
        t("Agent subagents"),
        <>
          {field(
            "concurrency",
            t("Foreground concurrency"),
            t("Run this many children at once. Background requests start all children together."),
            "count",
          )}
          {choice(
            t("Implementation effort"),
            t("Reasoning level for implementation tasks."),
            data.implementation_effort,
            ["off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent"],
            (v) => void save("implementation_effort", v),
          )}
          {field(
            "model",
            t("Subagent model"),
            t("Leave empty to use the parent model when the child names none."),
            "model",
          )}
          {field(
            "max_running",
            t("Running children per session"),
            t("Enter a positive whole number or unlimited."),
            "limit",
          )}
          {field(
            "max_sessions",
            t("Sessions started on this machine"),
            t("Limit concurrent StartSession calls from one session. Enter a positive whole number or unlimited."),
            "limit",
          )}
        </>,
      );
    case "accounts":
      return section(
        t("Agent account limits"),
        <>
          {choice(
            t("All accounts over the limit"),
            t("Choose the least used account, block the request or switch providers."),
            data.when_all_over_limit,
            ["least-used", "block", "other-provider"],
            (v) => void save("when_all_over_limit", v),
          )}
          {field(
            "fallback_model",
            t("Fallback model"),
            t(
              "Choose a model on another provider. Setting it also redirects requests after retries on server or network failures.",
            ),
            "model",
          )}
          {Object.entries(data.start_on === "order" ? data.accounts : {}).map(([provider, names]) => {
            const values = names.map((_, i) => String(i));
            return choice(
              t("Default account for {provider}", { provider }),
              t("Tried first while below the limit."),
              String(names.indexOf(data.defaults[provider] ?? "")),
              ["-1", ...values],
              (id) => void save("default:" + provider, names[Number(id)] ?? null),
              [t("Account order"), ...names],
            );
          })}
        </>,
      );
    case "headroom_env":
      return section(t("Headroom service"), <Environment names={data.headroom_keys} disabled={disabled} save={save} />);
  }
}
