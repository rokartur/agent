// What new threads start with: the model and its reasoning, the model that stands in for it and the permissions, on
// this device and over it in one project. Adapted from T3 Code,
// apps/web/src/components/settings/ProjectDefaultsSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuGroup, MenuLabel, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@rokartur/ui/menu";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState, type ReactNode } from "react";
import type { ProjectThreadDefaults, ProviderRouting } from "./bindings";
import { choiceLabel, modeIcon, type Choice } from "./composer-models";
import { Icon, SurfaceGlyph } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { ModelBrowser } from "./model-picker";
import { ModelLogo } from "./model-logo";
import type { FieldInheritance } from "./settings-inheritance";
import { SettingResetButton, SettingsLockContext, SettingsRow } from "./settings-layout";
import { folderName, SettingInheritance } from "./settings-scope";
import { useSessionLimits } from "./settings-session-limits";
import { modelChoices, startsWith } from "./thread-defaults-model";
import { ConfirmDialog } from "./tool-settings-layout";

type Key = "model" | "thinking" | "permission_mode";
/** One default and its value; null goes back to what is under it. */
type Edit = readonly [Key, string | null];

const ROUTING = ["provider-routing"];
const PROJECTS = ["project-thread-defaults"];
const PICKER = "max-w-full shrink-0 gap-1.5 font-normal";

const MODES: readonly { value: string; label: string; description: string }[] = [
  { value: "ask", label: msg("Ask"), description: msg("Ask before commands and file changes.") },
  {
    value: "accept edits",
    label: msg("Auto-accept edits"),
    description: msg("Auto-approve edits, ask before other actions."),
  },
  { value: "auto", label: msg("Auto"), description: msg("Approve routine actions, ask before the rest.") },
  { value: "full access", label: msg("Full access"), description: msg("Allow commands and edits without prompts.") },
];

export const unset = (project: string): ProjectThreadDefaults => ({
  project,
  model: "",
  thinking: "",
  permission_mode: "",
  efforts: [],
});

/** The defaults in `project`, or on this device, and the way to change them. */
export function useThreadDefaults(project: string | undefined) {
  const client = useQueryClient();
  const enabled = platformContext().isDesktop;
  const device = useQuery({
    queryKey: ROUTING,
    queryFn: () => invoke<ProviderRouting>("provider_routing", { change: null }),
    retry: false,
    enabled,
  });
  const projects = useQuery({
    queryKey: PROJECTS,
    queryFn: () => invoke<ProjectThreadDefaults[]>("project_thread_defaults", { change: null }),
    retry: false,
    enabled,
  });
  const save = useMutation({
    scope: { id: "thread-defaults" },
    mutationFn: async ({ edits, projects }: { edits: readonly Edit[]; projects: readonly string[] }) => {
      for (const [key, value] of edits) {
        if (projects.length === 0)
          client.setQueryData(
            ROUTING,
            await invoke("provider_routing", { change: { type: "preference", key, value: value ?? "" } }),
          );
        for (const project of projects)
          client.setQueryData(PROJECTS, await invoke("project_thread_defaults", { change: { project, key, value } }));
      }
    },
  });
  if (!device.data || !projects.data) return null;
  const others = projects.data;
  return {
    device: device.data,
    own: project === undefined ? undefined : (others.find((entry) => entry.project === project) ?? unset(project)),
    others,
    disabled: device.data.managed || save.isPending,
    error: save.error && String(save.error),
    /** Sets the defaults at this scope. */
    set: (...edits: Edit[]) => save.mutateAsync({ edits, projects: project === undefined ? [] : [project] }),
    /** Drops the projects' own values of `keys`. */
    dropOwn: (...keys: Key[]) =>
      save.mutate({ edits: keys.map((key) => [key, null]), projects: others.map((entry) => entry.project) }),
  };
}

type Defaults = NonNullable<ReturnType<typeof useThreadDefaults>>;

/** The layers of a default: the project over this device over what Agent ships with. */
function layersOf(
  project: string | undefined,
  value: { own: string; device: string; builtIn: string },
  overriddenBy: FieldInheritance["overriddenBy"],
): FieldInheritance {
  const ofDevice = value.device !== value.builtIn;
  const layer = (key: "device" | "default", label: string, shown: string | null, effective: boolean) => ({
    key,
    label,
    value: shown,
    effective,
  });
  const below = [
    layer("device", msg("This device"), ofDevice ? value.device : null, !value.own && ofDevice),
    layer("default", msg("Default"), value.builtIn, !value.own && !ofDevice),
  ];
  const told = (source: string) => ({ summary: source, message: { source } });
  if (project === undefined)
    return ofDevice
      ? { state: "device", ...told(msg("Set on this device")), layers: below, overriddenBy }
      : { state: "default", ...told(msg("Built-in default")), layers: below, overriddenBy };
  const top = { key: "project", label: folderName(project), value: value.own || null, effective: !!value.own } as const;
  return value.own
    ? { state: "overridden", ...told(msg("Overridden for this project")), layers: [top, ...below], overriddenBy: [] }
    : { state: "inherited", ...told(msg("Inherited from this device")), layers: [top, ...below], overriddenBy: [] };
}

function Row({
  id,
  title,
  description,
  project,
  inheritance,
  defaults,
  drop,
  reset,
  status,
  control,
}: {
  id: string;
  title: string;
  description: string;
  project: string | undefined;
  inheritance: FieldInheritance;
  defaults: Defaults;
  /** Drops the projects' own values. */
  drop: () => void;
  /** What goes back to what is under it, while there is something to go back from. */
  reset?: { label: string; run: () => void };
  status?: ReactNode;
  control: ReactNode;
}) {
  const t = useTranslation();
  const titleId = `${id}-title`;
  return (
    // A project can set these although the rows beside them are this device's.
    <SettingsLockContext value="">
      <SettingsRow
        id={id}
        title={title}
        titleId={titleId}
        description={description}
        status={defaults.error ? <span role="alert">{defaults.error}</span> : status}
        managed={defaults.device.managed}
        reset={
          reset && !defaults.device.managed ? (
            <SettingResetButton
              label={project === undefined ? reset.label : t("Reset to inherited value")}
              describedBy={titleId}
              onReset={reset.run}
            />
          ) : undefined
        }
        inheritance={<SettingInheritance inheritance={inheritance} describedBy={titleId} resetOverride={drop} />}
        quietInheritance={inheritance.state !== "overridden" && inheritance.overriddenBy.length === 0}
        control={control}
      />
    </SettingsLockContext>
  );
}

/** The button of a model and the same list of models the composer opens. */
export function ModelButton({
  name,
  choices,
  value,
  shown,
  disabled,
  align = "end",
  onPick,
}: {
  name: string;
  choices: Choice[];
  value: string;
  /** The words in place of the model's name. */
  shown?: string;
  disabled: boolean;
  align?: "start" | "end";
  onPick: (value: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const current = choices.find((choice) => choice.value === value);
  const label = shown ?? (current ? choiceLabel(current) : value);
  const option = { id: "model", name, category: "model", current: value, choices, via_mode: false };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        disabled={disabled}
        render={<Button variant="secondary" size="sm" aria-label={`${name}: ${label}`} className={PICKER} />}
      >
        {!shown && current && <ModelLogo choice={current} size={14} />}
        <span className="truncate">{label}</span>
      </PopoverTrigger>
      <PopoverContent
        align={align}
        aria-label={name}
        initialFocus={() => search.current}
        className="flex max-h-(--available-height) w-[min(360px,90vw)] max-w-none flex-col overflow-hidden p-0"
        onMouseDown={(event) => {
          if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
        }}
      >
        <ModelBrowser
          session=""
          builtIn
          provider="Agent"
          option={option}
          search={search}
          close={() => setOpen(false)}
          onOption={(_, picked) => onPick(picked)}
        />
      </PopoverContent>
    </Popover>
  );
}

/** The levels of reasoning of a model, with the one it has without a choice marked. */
export function EffortButton({
  levels,
  value,
  inherited,
  disabled,
  align = "end",
  onPick,
}: {
  levels: readonly string[];
  value: string;
  inherited: string;
  disabled: boolean;
  align?: "start" | "end";
  onPick: (value: string) => void;
}) {
  const t = useTranslation();
  const named = (level: string) => choiceLabel({ name: level, value: level });
  const shown = value === inherited ? t("{level} · Default", { level: named(value) }) : named(value);
  return (
    <Menu modal={false}>
      <MenuTrigger
        disabled={disabled}
        render={
          <Button variant="secondary" size="sm" aria-label={`${t("Reasoning")}: ${shown}`} className={PICKER}>
            <SurfaceGlyph name="gauge" className="size-3.5 text-muted" />
            {shown}
          </Button>
        }
      />
      <MenuContent align={align} className="min-w-52">
        <MenuGroup>
          <MenuLabel>{t("Reasoning")}</MenuLabel>
          <MenuRadioGroup value={value} onValueChange={(level: string) => onPick(level)}>
            {levels.map((level) => (
              <MenuRadioItem key={level} value={level} closeOnSelect>
                {named(level)}
                {level === inherited && level !== value && (
                  <span className="-mr-5 ml-auto shrink-0 text-xs text-muted">{t("Default")}</span>
                )}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuGroup>
      </MenuContent>
    </Menu>
  );
}

/** The model new threads start with and its reasoning. */
export function DefaultModelRow({ project }: { project?: string }) {
  const t = useTranslation();
  const defaults = useThreadDefaults(project);
  if (!defaults) return null;
  const { device, own, others } = defaults;
  const [builtInModel, builtInThinking] = device.built_in;
  const { model, thinking, levels, inherited } = startsWith(device, own);
  const choices = modelChoices(device, model);
  const named = (id: string) => device.model_names[id] ?? id;
  const told = (id: string, level: string) =>
    [id && named(id), level && choiceLabel({ name: level, value: level })].filter(Boolean).join(" · ");
  const pinned = project === undefined && !!device.default_model;
  const set = own?.model || own?.thinking;
  const changed = project === undefined ? device.model !== builtInModel || device.thinking !== builtInThinking : !!set;
  return (
    <Row
      id="default-model"
      title={t("Model")}
      description={
        pinned
          ? t("Pinned by default_model in your CLI settings.")
          : project === undefined
            ? t("Default model for new threads. Projects can override it.")
            : t("Model for new threads in this project.")
      }
      project={project}
      defaults={defaults}
      inheritance={layersOf(
        project,
        {
          own: told(own?.model ?? "", own?.thinking ?? ""),
          device: told(device.default_model || device.model, device.default_thinking || device.thinking),
          builtIn: told(builtInModel, builtInThinking),
        },
        others
          .filter((entry) => entry.model || entry.thinking)
          .map((entry) => ({
            project: folderName(entry.project),
            path: entry.project,
            value: told(entry.model, entry.thinking),
          })),
      )}
      drop={() => defaults.dropOwn("model", "thinking")}
      reset={
        changed && !pinned
          ? {
              label: t("Reset default model to default"),
              run: () => void defaults.set(["model", null], ["thinking", null]),
            }
          : undefined
      }
      control={
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-1.5">
          <ModelButton
            name={t("Default model")}
            choices={choices}
            value={model}
            disabled={defaults.disabled || pinned}
            onPick={(picked) => void defaults.set(["model", picked])}
          />
          <EffortButton
            levels={levels}
            value={thinking}
            inherited={inherited}
            disabled={defaults.disabled || (project === undefined && !!device.default_thinking)}
            onPick={(level) => void defaults.set(["thinking", level])}
          />
        </div>
      }
    />
  );
}

/** The model of another provider a request goes to when its own has nothing left. */
export function FallbackModelRow() {
  const t = useTranslation();
  const defaults = useThreadDefaults(undefined);
  const { data, disabled, error, save } = useSessionLimits("accounts", false);
  if (!defaults || !data) return null;
  const { device } = defaults;
  const switches = data.when_all_over_limit === "other-provider";
  const model = data.fallback_model;
  const first = device.default_model || device.model;
  const pick = async (picked: string) => {
    if ((await save("fallback_model", picked)) && !switches) await save("when_all_over_limit", "other-provider");
  };
  const reset = async () => {
    if ((await save("fallback_model", "")) && switches) await save("when_all_over_limit", "least-used");
  };
  return (
    <SettingsRow
      id="fallback-model"
      title={t("Fallback model")}
      description={t(
        "Used when the model's provider is out of usage on every account, or keeps failing. Another provider's model.",
      )}
      status={
        error ? (
          <span role="alert">{error}</span>
        ) : (
          model && !switches && t("Used only when a provider keeps failing. Pick it again to use it over a limit too.")
        )
      }
      managed={device.managed}
      reset={
        model || switches ? (
          <SettingResetButton label={t("Reset fallback model to default")} onReset={() => void reset()} />
        ) : undefined
      }
      control={
        <ModelButton
          name={t("Fallback model")}
          choices={modelChoices(device, model, first)}
          value={model}
          shown={model ? undefined : switches ? t("Automatic") : t("None")}
          disabled={disabled}
          onPick={(picked) => void pick(picked)}
        />
      }
    />
  );
}

/** When new threads ask before they run a tool. */
export function DefaultPermissionsRow({ project }: { project?: string }) {
  const t = useTranslation();
  const [review, setReview] = useState(false);
  const defaults = useThreadDefaults(project);
  if (!defaults) return null;
  const { device, own, others } = defaults;
  const builtIn = device.built_in[2];
  const mode = own?.permission_mode || device.permission_mode;
  const named = (value: string) => {
    const known = MODES.find((mode) => mode.value === value);
    return known ? t(known.label) : value;
  };
  const icon = (value: string) => (
    <Icon name={modeIcon(value.replace(" ", "-"))} className="size-3.5 shrink-0 text-muted" />
  );
  const changed = project === undefined ? mode !== builtIn : !!own?.permission_mode;
  return (
    <>
      <Row
        id="default-permissions"
        title={t("Permissions")}
        description={
          project === undefined
            ? t("Default permissions for new threads. Projects can override them.")
            : t("Permissions for new threads in this project.")
        }
        project={project}
        defaults={defaults}
        inheritance={layersOf(
          project,
          {
            own: own?.permission_mode ? named(own.permission_mode) : "",
            device: named(device.permission_mode),
            builtIn: named(builtIn),
          },
          others
            .filter((entry) => entry.permission_mode)
            .map((entry) => ({
              project: folderName(entry.project),
              path: entry.project,
              value: named(entry.permission_mode),
            })),
        )}
        drop={() => defaults.dropOwn("permission_mode")}
        reset={
          changed
            ? {
                label: t("Reset default permissions to default"),
                run: () => void defaults.set(["permission_mode", null]),
              }
            : undefined
        }
        control={
          <Menu modal={false}>
            <MenuTrigger
              disabled={defaults.disabled}
              render={
                <Button
                  variant="secondary"
                  size="sm"
                  aria-label={`${t("Default permissions")}: ${named(mode)}`}
                  className={PICKER}
                >
                  <span className="flex w-35 items-center gap-1.5">
                    {icon(mode)}
                    <span className="flex-1 truncate text-start">{named(mode)}</span>
                    <Icon name="chevron-down" className="size-3.5 shrink-0 text-muted" />
                  </span>
                </Button>
              }
            />
            <MenuContent align="end" className="min-w-64">
              <MenuRadioGroup
                value={mode}
                onValueChange={(value: string) => {
                  if (value === "full access") setReview(true);
                  else if (value !== mode) void defaults.set(["permission_mode", value]);
                }}
              >
                {MODES.map(({ value, label, description }) => (
                  <MenuRadioItem key={value} value={value} closeOnSelect className="h-auto py-1.5">
                    {icon(value)}
                    <span className="flex min-w-0 flex-col">
                      <span>{t(label)}</span>
                      <span className="text-xs text-muted">{t(description)}</span>
                    </span>
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            </MenuContent>
          </Menu>
        }
      />
      {review && (
        <ConfirmDialog
          title={t("Allow full access?")}
          description={
            project === undefined
              ? t("New Agent threads can run commands and edit files without asking. Deny rules still apply.")
              : t("New threads in this project can run commands and edit files without asking. Deny rules still apply.")
          }
          confirmLabel={t("Allow full access")}
          danger
          onClose={() => setReview(false)}
          onConfirm={() =>
            defaults.set(["permission_mode", "full access"]).then(
              () => true,
              () => false,
            )
          }
        />
      )}
    </>
  );
}
