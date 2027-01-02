// The dialog that makes or edits a scheduled task. Adapted from T3 Code,
// apps/web/src/components/settings/ScheduledTasksSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import {
  ComboboxChevron,
  ComboboxControl,
  ComboboxInput,
  ComboboxLabel,
  ComboboxList,
  ComboboxPopup,
  ComboboxRoot,
  ComboboxSearchIcon,
} from "@rokartur/ui/combobox";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { useId, useState, type ReactNode } from "react";
import type { Definition, FilterOp, SendMode, ThreadMode } from "./automations-ipc";
import {
  errorText,
  FILTER_OP_LABEL,
  filterForm,
  folderName,
  formProblem,
  HERE,
  hostOf,
  localInput,
  MAX_COALESCE_SECONDS,
  MAX_FILTERS,
  MIN_COALESCE_SECONDS,
  nextHour,
  SEND_MODES,
  shownDays,
  THREAD_MODE_LABEL,
  toggleDay,
  TRIGGER_LABEL,
  WEEK,
  WORKSPACE_LABEL,
  workspaceOf,
  type FormProblem,
  type TaskForm,
  type TriggerKind,
  type Unit,
} from "./automations-model";
import { RunsOnSelect } from "./automations-environment";
import { WebhookAddressField } from "./automations-webhook";
import { ChoiceSelect } from "./choice-select";
import { DateField } from "./date-field";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { LOCAL } from "./environment-ipc";
import { msg, useLocale, useTranslation } from "./internationalization";
import { projects, sessions } from "./ipc";
import { PanelText } from "./panel-text";
import { pickFolder } from "./project-sources-ipc";
import { providersView } from "./providers-ipc";
import { EffortButton, ModelButton, unset, useThreadDefaults } from "./settings-new-threads";
import { inEffect, modelChoices, startsWith } from "./thread-defaults-model";
import { availableModes } from "./worktrees";
import { BaseRefPicker, useWorktreeOptions } from "./worktrees.tsx";

/** The chat the settings were opened from, which a task can be bound to. */
export type OpenSession = { id: string; title: string };

export const WEBHOOK_PROMPT = "Handle this webhook:\n{{body}}";
const KINDS: TriggerKind[] = ["fixed_time", "once", "interval", "webhook", "cron"];
const UNITS: { value: Unit; label: string }[] = [
  { value: "minutes", label: msg("minutes") },
  { value: "hours", label: msg("hours") },
  { value: "days", label: msg("days") },
];
const PICK_FOLDER = "\0pick";

type Problem = (field: FormProblem["field"]) => string | undefined;
type FieldsProps = { form: TaskForm; error: Problem; set: (patch: Partial<TaskForm>) => void };

export function TaskDialog({
  initial,
  session,
  definitions,
  webhookDenial,
  onSave,
  onClose,
}: {
  initial: TaskForm;
  session: OpenSession | undefined;
  /** The workflows a task can run; none while workflows are off. */
  definitions: Definition[];
  /** Why a policy keeps webhook tasks off; null when none does. */
  webhookDenial: string | null;
  /** Rejects when the task was not saved. */
  onSave: (form: TaskForm) => Promise<void>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [form, setForm] = useState(initial);
  const [problem, setProblem] = useState<FormProblem | null>(null);
  const [failure, setFailure] = useState("");
  const [saving, setSaving] = useState(false);
  const set = (patch: Partial<TaskForm>) => setForm((old) => ({ ...old, ...patch }));
  const submit = async () => {
    const found = formProblem(form, Date.now(), t);
    setProblem(found);
    setFailure("");
    if (found) return;
    setSaving(true);
    try {
      await onSave(form);
      onClose();
    } catch (error) {
      setFailure(errorText(error));
      setSaving(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(open, { reason }) => {
        // A stray press beside the dialog would lose what was typed.
        if (!open && !saving && reason !== "outside-press") onClose();
      }}
    >
      <DialogPopup className="flex w-[min(96vw,36rem)] flex-col overflow-hidden">
        <DialogHeader
          title={initial.id ? t("Edit task") : t("New task")}
          description={t(
            "Run a prompt automatically on an interval, at a fixed time, once at a set date, or when a webhook is called.",
          )}
        />
        <DialogBody className="flex min-h-0 flex-col">
          <form
            className="flex min-h-0 flex-col"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            <fieldset disabled={saving} className="-mx-6 min-h-0 min-w-0 space-y-5 overflow-y-auto px-6 pb-6">
              {failure && (
                <p role="alert" className="text-sm text-danger">
                  {failure}
                </p>
              )}
              <TaskFields
                form={form}
                error={(field) => (problem?.field === field ? problem.message : undefined)}
                set={set}
                session={session}
                definitions={definitions}
                webhookDenial={webhookDenial}
              />
            </fieldset>
            <DialogFooter className="mt-0">
              <Button type="button" size="sm" variant="secondary" onClick={onClose} disabled={saving}>
                {t("Cancel")}
              </Button>
              <Button type="submit" size="sm" variant="primary" loading={saving}>
                {initial.id ? t("Save task") : t("Create task")}
              </Button>
            </DialogFooter>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function TaskFields({
  form,
  error,
  set,
  session,
  definitions,
  webhookDenial,
}: FieldsProps & { session: OpenSession | undefined; definitions: Definition[]; webhookDenial: string | null }) {
  const t = useTranslation();
  const chooseKind = (kind: TriggerKind) =>
    set({
      kind,
      ...(kind === "once" && !form.runAt && { runAt: localInput(nextHour(Date.now())) }),
      ...(kind === "webhook" && !form.prompt.trim() && { prompt: WEBHOOK_PROMPT }),
    });
  return (
    <>
      {!form.bot && <RunsOn form={form} set={set} />}
      <Input
        label={t("Name")}
        value={form.title}
        placeholder={t("e.g. Check for Sentry issues")}
        autoFocus={!form.id}
        autoComplete="off"
        error={error("title")}
        onChange={(event) => set({ title: event.target.value })}
      />
      <Destination form={form} error={error} set={set} session={session} />
      {form.threadMode === "new_thread" && <Place form={form} error={error} set={set} />}
      <Textarea
        label={form.workflow ? t("Input for the workflow") : t("Prompt")}
        value={form.prompt}
        rows={3}
        placeholder={t("What should the agent do each time this runs?")}
        className="max-h-64 overflow-y-auto"
        error={error("prompt")}
        onChange={(event) => set({ prompt: event.target.value })}
      />
      {form.threadMode === "new_thread" && !form.bot && <ModelField form={form} set={set} />}
      {definitions.length > 0 && (
        <Field label={t("Workflow")}>
          <ChoiceSelect
            label={t("Workflow")}
            className="w-full"
            value={form.workflow}
            options={[
              { value: "", label: t("None: send the prompt") },
              ...definitions.map(({ file, name }) => ({ value: file, label: name || file })),
            ]}
            onChange={(workflow) => set({ workflow })}
          />
        </Field>
      )}
      <div className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-sm font-medium">{t("Schedule")}</span>
          <SegmentedControlRoot
            label={t("Schedule type")}
            options={KINDS.map((kind) => ({ value: kind, label: t(TRIGGER_LABEL[kind]) }))}
            value={form.kind}
            onValueChange={(value) => {
              const kind = KINDS.find((one) => one === value);
              if (kind) chooseKind(kind);
            }}
          >
            <SegmentedControlList />
          </SegmentedControlRoot>
        </div>
        {form.kind === "webhook" && webhookDenial && (
          <p className="text-xs text-warning">
            <PanelText text={webhookDenial} session="" />
          </p>
        )}
        <Schedule form={form} error={error} set={set} />
      </div>
      <Field label={t("Runs at once")} hint={t("optional")}>
        <Input
          label={t("Runs at once")}
          hideLabel
          inputMode="numeric"
          value={form.concurrency}
          placeholder={t("No limit")}
          error={error("concurrency")}
          description={t("More runs than this wait their turn.")}
          onChange={(event) => set({ concurrency: event.target.value })}
        />
      </Field>
      <SwitchLine
        label={t("Enabled")}
        description={t("Disabled tasks stay saved but do not run.")}
        checked={form.enabled}
        onChange={(enabled) => set({ enabled })}
      />
    </>
  );
}

/** A label over its control, with what the value may be at the end of the label's line. */
function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="space-y-1.5">
      <div className="flex items-baseline justify-between text-sm font-medium">
        {label}
        {hint && <span className="text-[0.6875rem] font-normal text-muted">{hint}</span>}
      </div>
      {children}
    </div>
  );
}

function SwitchLine({
  label,
  description,
  checked,
  onChange,
}: {
  label: string;
  description: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex items-center justify-between gap-4">
      <div className="min-w-0 space-y-1">
        <p className="text-sm font-medium">{label}</p>
        <p id={id} className="text-sm text-muted">
          {description}
        </p>
      </div>
      <Switch aria-label={label} aria-describedby={id} checked={checked} onCheckedChange={onChange} />
    </div>
  );
}

/** A thread, a workspace, a branch and a model of one computer mean nothing on another. */
function RunsOn({ form, set }: Pick<FieldsProps, "form" | "set">) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions }).data ?? [];
  const thread = form.threadMode === "new_thread" ? undefined : list.find((one) => one.id === form.thread);
  return (
    <Field label={t("Runs on")}>
      <RunsOnSelect
        command={thread?.command ?? form.command}
        onPick={(command) => set({ command, thread: null, workspace: null, model: "", effort: "" })}
      />
    </Field>
  );
}

const THREAD_MODES: ThreadMode[] = ["new_thread", "continue", "fresh_session"];

function Destination({ form, error, set, session }: FieldsProps & { session: OpenSession | undefined }) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions }).data ?? [];
  const host = hostOf(list.find((one) => one.id === form.thread)?.command ?? form.command);
  const threads = list
    .filter((one) => !one.side_parent && hostOf(one.command) === host)
    .map((one) => ({ value: one.id, label: one.title }));
  if (form.thread && !threads.some((one) => one.value === form.thread))
    threads.push({ value: form.thread, label: t("Thread {id}", { id: form.thread }) });
  const detail: Record<ThreadMode, string> = {
    new_thread: form.bot
      ? t("Each run goes on in the bot's chat. Work in a worktree of its own gets a new thread.")
      : t("Each run starts a new thread with the workspace and model below."),
    continue: t("Each run continues this conversation, in its workspace and with its current model."),
    fresh_session: t("Each run starts a fresh session in this thread, without earlier runs' context."),
  };
  const modes: SendMode[] = ["queue", "auto"];
  return (
    <>
      <Field label={t("Destination")}>
        <ChoiceSelect
          label={t("Destination")}
          className="w-full"
          value={form.threadMode}
          options={THREAD_MODES.map((mode) => ({ value: mode, label: t(THREAD_MODE_LABEL[mode]) }))}
          onChange={(threadMode) =>
            set({ threadMode, thread: threadMode === "new_thread" ? null : (form.thread ?? session?.id ?? null) })
          }
        />
        {form.threadMode !== "new_thread" && (
          <ComboboxRoot
            label={t("Destination thread")}
            options={threads}
            value={form.thread ?? ""}
            onValueChange={(thread) => thread && set({ thread })}
          >
            <ComboboxLabel className="sr-only" />
            <ComboboxControl>
              <ComboboxSearchIcon />
              <ComboboxInput placeholder={t("Search all threads...")} />
              <ComboboxChevron />
            </ComboboxControl>
            <ComboboxPopup>
              <ComboboxList className="max-h-72" empty={<Empty text={t("No threads found.")} />} />
            </ComboboxPopup>
          </ComboboxRoot>
        )}
        <p className="text-sm text-muted">{detail[form.threadMode]}</p>
        {error("thread") && (
          <p role="alert" className="text-xs text-danger">
            {error("thread")}
          </p>
        )}
      </Field>
      {form.threadMode === "continue" && (
        <Field label={t("Delivery")}>
          <ChoiceSelect
            label={t("Delivery")}
            className="w-full"
            value={form.sendMode}
            options={modes.map((mode) => ({ value: mode, label: t(SEND_MODES[mode].label) }))}
            onChange={(sendMode) => set({ sendMode })}
          />
          <p className="text-xs text-muted">{t(SEND_MODES[form.sendMode].description)}</p>
        </Field>
      )}
    </>
  );
}

const Empty = ({ text }: { text: string }) => <p className="px-2 py-3 text-center text-sm text-muted">{text}</p>;

/** The project a new thread works in and where in it. */
function Place({ form, error, set }: FieldsProps) {
  const t = useTranslation();
  const placed = !!form.project && !form.bot && hostOf(form.command) === LOCAL;
  const options = useWorktreeOptions(placed ? form.project : null);
  if (!placed) return <ProjectField form={form} set={set} />;
  const mode = form.workspace?.mode ?? options.data?.default_mode ?? "local";
  const modes = options.data ? availableModes(options.data) : [];
  return (
    <>
      <div className="grid gap-3 sm:grid-cols-2">
        <ProjectField form={form} set={set} />
        <Field label={t("Workspace")}>
          <ChoiceSelect
            label={t("Workspace")}
            className="w-full"
            value={mode}
            disabled={!options.data}
            shown={options.isPending ? t("Reading the repository…") : undefined}
            options={(["new", "local", "existing"] as const)
              .filter((one) => one === mode || modes.includes(one))
              .map((one) => ({ value: one, label: t(WORKSPACE_LABEL[one]) }))}
            onChange={(one) => set({ workspace: workspaceOf(one) })}
          />
        </Field>
      </div>
      {options.error && (
        <p role="alert" className="text-xs text-danger">
          {errorText(options.error)}
        </p>
      )}
      {mode === "new" && options.data && (
        <Field label={t("Base branch")}>
          <BaseRefPicker
            field
            options={options.data}
            value={form.workspace?.mode === "new" ? form.workspace.start_from : ""}
            onChange={(ref) => set({ workspace: { mode, prefix: null, repositories: [], start_from: ref } })}
          />
        </Field>
      )}
      {mode === "existing" && (
        <Input
          label={t("Checkout path")}
          value={form.workspace?.mode === "existing" ? form.workspace.path : ""}
          placeholder="/path/to/checkout"
          autoComplete="off"
          spellCheck={false}
          error={error("workspace")}
          onChange={(event) => set({ workspace: { mode, path: event.target.value } })}
        />
      )}
    </>
  );
}

/** The model a new thread starts with. Agent runs every one of them, so a pick moves the task of another agent to it. */
function ModelField({ form, set }: Pick<FieldsProps, "form" | "set">) {
  const t = useTranslation();
  const defaults = useThreadDefaults(form.project || undefined);
  const agents = useQuery({ queryKey: ["providers"], queryFn: providersView });
  if (hostOf(form.command) !== LOCAL)
    return (
      <Field label={t("Model")}>
        <p className="text-sm text-muted">{t("The default model of the computer it runs on.")}</p>
      </Field>
    );
  if (!defaults) return null;
  const other = !!form.command[0] && folderName(form.command[0]) !== "agent";
  const known = agents.data?.providers.find((one) => one.command.join(" ") === form.command.join(" "));
  const { device, own = unset("") } = defaults;
  const levelsOf = (model: string) => device.model_efforts[model] ?? device.efforts;
  const value = other ? "" : form.model || startsWith(device, own).model;
  const levels = levelsOf(value);
  const inherited = startsWith(device, { ...own, model: value, efforts: levels }).thinking;
  return (
    <Field label={t("Model")}>
      <div className="flex flex-wrap items-center gap-2">
        <ModelButton
          name={t("Model")}
          choices={modelChoices(device, value)}
          value={value}
          shown={other ? (known?.name ?? form.command.join(" ")) : undefined}
          disabled={false}
          align="start"
          onPick={(model) =>
            set({
              model,
              effort: levelsOf(model).includes(form.effort) ? form.effort : "",
              ...(other && { command: ["agent", "serve"] }),
            })
          }
        />
        {!other && (
          <EffortButton
            levels={levels}
            value={form.effort ? inEffect(levels, form.effort) : inherited}
            inherited={inherited}
            disabled={false}
            align="start"
            onPick={(effort) => set({ effort })}
          />
        )}
      </div>
    </Field>
  );
}

function ProjectField({ form, set }: Pick<FieldsProps, "form" | "set">) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["projects"], queryFn: projects }).data ?? [];
  const twice = (name: string) => list.filter((one) => one.name === name).length > 1;
  const options = list.map(({ name, path }) => ({ value: path, label: twice(name) ? `${name} (${path})` : name }));
  if (form.project && !list.some((one) => one.path === form.project))
    options.push({ value: form.project, label: folderName(form.project) });
  // A branch or a checkout of one project means nothing in another.
  const move = (project: string) =>
    set({
      project,
      workspace: form.workspace && project !== form.project ? workspaceOf(form.workspace.mode) : form.workspace,
    });
  const pick = async () => {
    const folder = await pickFolder(form.project || null);
    if (folder) move(folder);
  };
  return (
    <Field label={t("Project")}>
      <ChoiceSelect
        label={t("Project")}
        className="w-full"
        value={form.project}
        options={[
          ...options,
          { value: "", label: t("No project") },
          { value: PICK_FOLDER, label: t("Choose folder…") },
        ]}
        onChange={(value) => (value === PICK_FOLDER ? void pick() : move(value))}
      />
    </Field>
  );
}

/** The name of the zone a fixed time is read in, such as "Poland Time". */
function zoneName(timeZone: string, locale: string): string {
  const parts = new Intl.DateTimeFormat(locale, { timeZone, timeZoneName: "shortGeneric" }).formatToParts(new Date());
  return parts.find((part) => part.type === "timeZoneName")!.value;
}

function Schedule({ form, error, set }: FieldsProps) {
  const { translate: t, formattingLocale } = useLocale();
  switch (form.kind) {
    case "fixed_time": {
      const days = shownDays(form.weekdays);
      return (
        <div className="flex flex-wrap items-center gap-3">
          <div className="flex items-center gap-2">
            <span className="text-sm font-medium">{t("Run at")}</span>
            <DateField
              kind="time"
              label={t("Run at")}
              hideLabel
              className="w-32"
              value={form.time}
              error={error("time")}
              onChange={(time) => set({ time })}
            />
            <span className="text-xs text-muted">{zoneName(form.timeZone || HERE, formattingLocale)}</span>
            <span className="text-xs text-muted">{t("on")}</span>
          </div>
          <div
            role="group"
            aria-label={t("Days to run")}
            className="flex h-7 rounded-control border border-border-control"
          >
            {WEEK.map(({ day, label, short }) => (
              <button
                key={day}
                type="button"
                aria-label={t(label)}
                aria-pressed={days.includes(day)}
                className="min-w-7 px-1.5 text-sm first:rounded-l-[0.4375rem] last:rounded-r-[0.4375rem] hover:bg-hover focus-visible:z-1 aria-pressed:bg-selected"
                onClick={() => set({ weekdays: toggleDay(form.weekdays, day) })}
              >
                {t(short)}
              </button>
            ))}
          </div>
        </div>
      );
    }
    case "once":
      return (
        <div className="flex items-center gap-2">
          <span className="text-sm font-medium">{t("Run on")}</span>
          <DateField
            kind="datetime"
            label={t("Run on")}
            hideLabel
            className="w-56"
            value={form.runAt}
            error={error("runAt")}
            onChange={(runAt) => set({ runAt })}
          />
        </div>
      );
    case "interval":
      return (
        <div className="flex items-center gap-2">
          <span className="text-sm font-medium">{t("Run every")}</span>
          <div className="w-24">
            <Input
              label={t("Run every")}
              hideLabel
              inputMode="numeric"
              value={form.every}
              error={error("every")}
              onChange={(event) => set({ every: event.target.value })}
            />
          </div>
          <ChoiceSelect
            label={t("Unit")}
            value={form.unit}
            options={UNITS.map((unit) => ({ ...unit, label: t(unit.label) }))}
            onChange={(unit) => set({ unit })}
          />
        </div>
      );
    case "cron":
      return (
        <Input
          label={t("Cron expression")}
          hideLabel
          value={form.cron}
          spellCheck={false}
          autoComplete="off"
          error={error("cron")}
          description={t("Minute, hour, day of month, month and weekday, in {zone}.", {
            zone: zoneName(form.timeZone || HERE, formattingLocale),
          })}
          onChange={(event) => set({ cron: event.target.value })}
        />
      );
    case "webhook":
      return <WebhookFields form={form} error={error} set={set} />;
    case "opened":
    case "pull_request":
    case "thread":
      return <p className="text-sm text-muted">{t("Choose another event in the bot's calendar.")}</p>;
  }
}

export function WebhookFields({ form, error, set }: FieldsProps) {
  const t = useTranslation();
  return (
    <div className="space-y-4">
      {form.id ? (
        <WebhookAddressField task={form.id} />
      ) : (
        <p className="text-sm text-muted">{t("The URL appears after you save.")}</p>
      )}
      <p className="text-xs text-muted">
        {t(
          "Each request runs the prompt. Use {bodyPath}, {headerName}, {queryName}, {body} or {request} in the prompt; only what it names reaches the agent.",
          {
            bodyPath: "{{body.path}}",
            headerName: "{{headers.name}}",
            queryName: "{{query.name}}",
            body: "{{body}}",
            request: "{{request}}",
          },
        )}
      </p>
      <Filters form={form} error={error} set={set} />
      <Field label={t("Duplicate request key")} hint={t("template, optional")}>
        <Input
          label={t("Duplicate request key")}
          hideLabel
          value={form.replayKey}
          placeholder="{{headers.delivery-id}}"
          spellCheck={false}
          autoComplete="off"
          error={error("replayKey")}
          onChange={(event) => set({ replayKey: event.target.value })}
        />
        <p className="text-xs text-muted">{t("Requests with the same key run only once within 7 days.")}</p>
      </Field>
      <Field label={t("Coalesce key")} hint={t("template, optional")}>
        <Input
          label={t("Coalesce key")}
          hideLabel
          value={form.coalesceKey}
          placeholder="{{body.id}}"
          spellCheck={false}
          autoComplete="off"
          error={error("coalesceKey")}
          onChange={(event) => set({ coalesceKey: event.target.value })}
        />
      </Field>
      <Field
        label={t("Coalesce window")}
        hint={t("seconds, {least} to {most}", { least: MIN_COALESCE_SECONDS, most: MAX_COALESCE_SECONDS })}
      >
        <Input
          label={t("Coalesce window")}
          hideLabel
          inputMode="numeric"
          value={form.coalesceWindow}
          error={error("coalesceWindow")}
          onChange={(event) => set({ coalesceWindow: event.target.value })}
        />
        <p className="text-xs text-muted">
          {t(
            "Coalescing runs the latest payload once when the window from the first delivery closes. Empty keys run normally.",
          )}
        </p>
      </Field>
      <SwitchLine
        label={t("Require signature")}
        description={t("Reject requests without a valid HMAC-SHA256 signature of the body.")}
        checked={form.signed}
        onChange={(signed) => set({ signed })}
      />
      {form.signed && <Signature form={form} error={error} set={set} />}
    </div>
  );
}

function Signature({ form, error, set }: FieldsProps) {
  const t = useTranslation();
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <Input
        label={t("Header")}
        value={form.signatureHeader}
        spellCheck={false}
        autoComplete="off"
        error={error("signatureHeader")}
        onChange={(event) => set({ signatureHeader: event.target.value })}
      />
      <Input
        label={t("Prefix")}
        value={form.signaturePrefix}
        placeholder={t("None")}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => set({ signaturePrefix: event.target.value })}
      />
      <Field label={t("Encoding")}>
        <ChoiceSelect
          label={t("Encoding")}
          className="w-full"
          value={form.signatureEncoding}
          options={[
            { value: "hex", label: "hex" },
            { value: "base64", label: "base64" },
          ]}
          onChange={(signatureEncoding) => set({ signatureEncoding })}
        />
      </Field>
      <Input
        label={t("Secret")}
        type="password"
        value={form.secret}
        autoComplete="off"
        spellCheck={false}
        placeholder={form.hasSecret ? t("Unchanged") : t("Shared secret")}
        error={error("secret")}
        onChange={(event) => set({ secret: event.target.value })}
      />
    </div>
  );
}

const FILTER_OPS = Object.keys(FILTER_OP_LABEL) as FilterOp[];

function Filters({ form, error, set }: FieldsProps) {
  const t = useTranslation();
  const { filters } = form;
  const patch = (id: number, next: Partial<(typeof filters)[number]>) =>
    set({ filters: filters.map((filter) => (filter.id === id ? { ...filter, ...next } : filter)) });
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0 space-y-1">
          <p className="text-sm font-medium">{t("Filters")}</p>
          <p className="text-sm text-muted">
            {t(
              "Run only when every filter matches. Other requests are logged as filtered. Separate “is one of” values with commas; a value can't contain a comma.",
            )}
          </p>
        </div>
        <Button
          type="button"
          size="sm"
          variant="secondary"
          className="shrink-0"
          disabled={filters.length >= MAX_FILTERS}
          onClick={() => set({ filters: [...filters, filterForm()] })}
        >
          <Icon name="plus" className="size-3.5" />
          {t("Add filter")}
        </Button>
      </div>
      {filters.map((filter, index) => {
        const number = index + 1;
        return (
          <div key={filter.id} className="space-y-2 pt-1">
            <div className="flex items-center gap-2">
              <div className="min-w-0 flex-1">
                <Input
                  label={t("Filter {number} path", { number })}
                  hideLabel
                  value={filter.path}
                  placeholder="body.action"
                  spellCheck={false}
                  autoComplete="off"
                  onChange={(event) => patch(filter.id, { path: event.target.value })}
                />
              </div>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                aria-label={t("Remove filter {number}", { number })}
                onClick={() => set({ filters: filters.filter((other) => other.id !== filter.id) })}
              >
                <Icon name="delete" className="size-4" />
              </Button>
            </div>
            <div className="flex items-center gap-2">
              <ChoiceSelect
                label={t("Filter {number} test", { number })}
                className="w-44"
                value={filter.op}
                options={FILTER_OPS.map((op) => ({ value: op, label: t(FILTER_OP_LABEL[op]) }))}
                onChange={(op) => patch(filter.id, { op })}
              />
              {filter.op !== "exists" && (
                <div className="min-w-0 flex-1">
                  <Input
                    label={t("Filter {number} value", { number })}
                    hideLabel
                    value={filter.value}
                    placeholder={filter.op === "is_one_of" ? "opened, reopened" : "opened"}
                    spellCheck={false}
                    autoComplete="off"
                    onChange={(event) => patch(filter.id, { value: event.target.value })}
                  />
                </div>
              )}
            </div>
          </div>
        );
      })}
      {error("filters") && (
        <p role="alert" className="text-xs text-danger">
          {error("filters")}
        </p>
      )}
    </div>
  );
}
