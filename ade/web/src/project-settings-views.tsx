// The parts of the project script editor that take plain props and call nothing, so they render to a string in a test
// (project-settings.test.tsx); project-settings.tsx wires them to the backend.

import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import type { ReactNode } from "react";
import { useTranslation } from "./internationalization";
import {
  ICONS,
  approvalNote,
  diffMark,
  fieldsOf,
  reviewButton,
  sortEffects,
  sourceNote,
  type Form,
  type Mode,
  type Preview,
  type Problem,
  type ScriptView,
  type Snapshot,
} from "./project-settings-model";

/** A notice at the top of the editor: what happened, and a way on when there is one. */
export function Alert({
  tone,
  title,
  children,
}: {
  tone: "warning" | "danger" | "info";
  title: string;
  children?: ReactNode;
}) {
  return (
    <AlertRoot tone={tone} open aria-label={title}>
      <AlertIcon />
      <AlertContent>
        <AlertTitle>{title}</AlertTitle>
        {children && <AlertDescription>{children}</AlertDescription>}
      </AlertContent>
    </AlertRoot>
  );
}

const LEVEL = { danger: "Danger", warning: "Warning", info: "Note" } as const;
const TONE = { danger: "danger", warning: "warning", info: "neutral" } as const;

// ---------------------------------------------------------------------------------------------------------------
// The list of actions.

export function ScriptList({
  scripts,
  blocked,
  full,
  busy,
  onAdd,
  onEdit,
  onDelete,
}: {
  scripts: ScriptView[];
  /** Why nothing can be saved, when that is so. */
  blocked: string | null;
  /** The project holds as many actions as T3 Code's menu shows. */
  full: boolean;
  busy: boolean;
  onAdd: () => void;
  onEdit: (script: ScriptView) => void;
  onDelete: (script: ScriptView) => void;
}) {
  const t = useTranslation();
  const reason = blocked ?? (full ? "A project holds at most 50 actions; delete one first." : null);
  return (
    <div className="flex flex-col gap-3">
      {scripts.length === 0 ? (
        <p className="rounded-md border border-border p-3 text-sm text-secondary">
          This project has no actions yet. An action is a command you run from the actions menu, the palette or a
          shortcut.
        </p>
      ) : (
        <ul aria-label={t("Actions")} className="flex flex-col gap-2">
          {scripts.map((script) => {
            const note = approvalNote(script);
            return (
              <li
                key={`${script.source}:${script.id}`}
                className="flex flex-col gap-1 rounded-md border border-border p-2 text-sm"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="flex min-w-0 items-center gap-2">
                    <span dir="auto" className="truncate font-medium">
                      {script.name}
                    </span>
                    <Badge tone="neutral" size="sm">
                      {script.source}
                    </Badge>
                    {script.run_on_worktree_create && (
                      <Badge tone="info" size="sm">
                        on worktree creation
                      </Badge>
                    )}
                    {script.run_on_settle && (
                      <Badge tone="info" size="sm">
                        on settle
                      </Badge>
                    )}
                  </span>
                  <span className="flex shrink-0 gap-1">
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy || blocked !== null}
                      aria-label={`Edit ${script.name}`}
                      onClick={() => onEdit(script)}
                    >
                      {t("Edit")}
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy || blocked !== null}
                      aria-label={`Delete ${script.name}`}
                      onClick={() => onDelete(script)}
                    >
                      Delete
                    </Button>
                  </span>
                </div>
                <pre className="max-h-20 overflow-auto font-mono text-xs whitespace-pre-wrap text-secondary">
                  {script.command}
                </pre>
                {note && (
                  <p className={`text-xs ${script.approval?.approved ? "text-secondary" : "text-warning"}`}>{note}</p>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {reason && (
        <p role="status" className="text-sm text-warning">
          {reason}
        </p>
      )}
      <div>
        <Button size="sm" variant="secondary" disabled={busy || reason !== null} onClick={onAdd}>
          Add action
        </Button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The form.

export function IconPicker({
  value,
  disabled,
  onChange,
}: {
  value: string;
  disabled: boolean;
  onChange: (icon: string) => void;
}) {
  const t = useTranslation();
  const label = ICONS.find((icon) => icon.id === value)?.label ?? "Play";
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button
            type="button"
            size="sm"
            variant="secondary"
            disabled={disabled}
            aria-label={t("Choose icon, now {label}", { label: t(label) })}
          />
        }
      >
        {t(label)}
      </PopoverTrigger>
      <PopoverContent>
        <ul aria-label="Icons" className="grid grid-cols-3 gap-2">
          {ICONS.map((icon) => (
            <li key={icon.id}>
              <button
                type="button"
                aria-pressed={icon.id === value}
                onClick={() => onChange(icon.id)}
                className="w-full rounded-md border border-border px-2 py-2 text-xs hover:bg-surface-muted aria-pressed:bg-surface-muted"
              >
                {t(icon.label)}
              </button>
            </li>
          ))}
        </ul>
      </PopoverContent>
    </Popover>
  );
}

function SwitchRow({
  label,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <div
      className={`flex items-center justify-between gap-3 rounded-md border border-border px-3 py-2 text-sm ${disabled ? "opacity-60" : ""}`}
    >
      <span>{label}</span>
      <Switch label={label} checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </div>
  );
}

export function ScriptForm({
  form,
  editing,
  mode,
  problem,
  busy,
  onChange,
  onReview,
  onCancel,
}: {
  form: Form;
  /** The action being edited, null for a new one. */
  editing: ScriptView | null;
  mode: Mode;
  problem: Problem | null;
  busy: boolean;
  onChange: (change: Partial<Form>) => void;
  onReview: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const fields = fieldsOf(editing);
  const lock = !fields.extra || busy;
  const error = (field: Problem["field"]) => (problem?.field === field ? problem.message : undefined);
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        onReview();
      }}
    >
      <div className="flex items-end gap-2">
        <IconPicker value={form.icon} disabled={lock} onChange={(icon) => onChange({ icon })} />
        <div className="min-w-0 flex-1">
          <Input
            label={t("Name")}
            dir="auto"
            autoComplete="off"
            autoFocus
            placeholder={t("Test")}
            value={form.name}
            error={error("name")}
            disabled={busy}
            onChange={(event) => onChange({ name: event.target.value })}
          />
        </div>
      </div>
      <Textarea
        label={t("Command")}
        value={form.command}
        rows={4}
        spellCheck={false}
        placeholder="bun test"
        className="font-mono text-xs"
        error={error("command")}
        disabled={busy}
        onChange={(event) => onChange({ command: event.target.value })}
      />
      {editing && (
        <p className="text-xs text-secondary">
          Shortcut: bind <span className="font-mono">script.{editing.id}.run</span> in the keyboard shortcuts. Renaming
          the action changes its id.
        </p>
      )}
      {fields.reason && <p className="text-xs text-secondary">{fields.reason}</p>}
      <Input
        label="Preview URL (optional)"
        placeholder="http://localhost:5173"
        autoComplete="off"
        description="Open this URL in the preview when this action runs."
        value={form.previewUrl}
        error={error("previewUrl")}
        disabled={lock}
        onChange={(event) => onChange({ previewUrl: event.target.value })}
      />
      <SwitchRow
        label="Run automatically on worktree creation"
        checked={form.runOnWorktreeCreate}
        disabled={lock}
        onChange={(runOnWorktreeCreate) => onChange({ runOnWorktreeCreate })}
      />
      <SwitchRow
        label="Wait for it to finish before the agent starts"
        checked={form.waitForSetup}
        disabled={lock || !form.runOnWorktreeCreate}
        onChange={(waitForSetup) => onChange({ waitForSetup })}
      />
      <SwitchRow
        label="Run in the session's worktree when the session settles"
        checked={form.runOnSettle}
        disabled={lock}
        onChange={(runOnSettle) => onChange({ runOnSettle })}
      />
      <SwitchRow
        label="Stop this action when the session settles"
        checked={form.stopOnSettle}
        disabled={lock}
        onChange={(stopOnSettle) => onChange({ stopOnSettle })}
      />
      <SwitchRow
        label="Open preview automatically when this action runs"
        checked={form.autoOpenPreview}
        disabled={lock || form.previewUrl.trim() === ""}
        onChange={(autoOpenPreview) => onChange({ autoOpenPreview })}
      />
      {(form.runOnWorktreeCreate || form.runOnSettle) && (
        <p className="text-xs text-secondary">
          Saving does not run this action and does not approve it. A script that runs by itself waits for you to approve
          its exact text.
        </p>
      )}
      {problem?.field === "form" && (
        <p role="alert" className="text-sm text-danger">
          {problem.message}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" size="sm" disabled={busy}>
          {busy ? t("Checking…") : mode.kind === "add" ? "Review new action" : "Review changes"}
        </Button>
      </div>
    </form>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The review: the text that will be written, what it does, and the button that writes it.

export function ReviewView({
  preview,
  mode,
  name,
  busy,
  onBack,
  onConfirm,
}: {
  preview: Preview;
  mode: Mode;
  name: string;
  busy: boolean;
  onBack: () => void;
  onConfirm: () => void;
}) {
  const t = useTranslation();
  const effects = sortEffects(preview.effects);
  const destructive = preview.needs_acknowledgement;
  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm">
        {destructive
          ? `Delete “${name}”?`
          : preview.unchanged
            ? "Nothing differs from the file now."
            : preview.creates_file
              ? `This creates ${preview.file}.`
              : `This changes ${preview.file}.`}{" "}
        <span className="text-secondary">Nothing is written until you confirm.</span>
      </p>
      <p className="font-mono text-xs break-all text-secondary">{preview.path}</p>
      {preview.diff.length > 0 && (
        <div
          role="group"
          aria-label={`Changes to ${preview.file}`}
          className="max-h-72 overflow-auto rounded-md border border-border bg-surface p-2 font-mono text-xs"
        >
          {preview.diff.map((line, at) => {
            const { mark, label } = diffMark(line);
            return (
              <div
                key={at}
                className={`flex gap-2 whitespace-pre-wrap ${line.kind === "add" ? "text-success" : line.kind === "remove" ? "text-danger" : "text-secondary"}`}
              >
                <span aria-hidden>{mark}</span>
                <span className="sr-only">{label}: </span>
                <span className="min-w-0 flex-1 break-all">{line.text}</span>
              </div>
            );
          })}
        </div>
      )}
      {effects.length > 0 && (
        <ul aria-label={t("What this does")} className="flex flex-col gap-1.5">
          {effects.map((effect, at) => (
            <li key={at} className="flex items-start gap-2 text-sm">
              <Badge tone={TONE[effect.level]} size="sm">
                {LEVEL[effect.level]}
              </Badge>
              <span className="min-w-0 flex-1">{effect.text}</span>
            </li>
          ))}
        </ul>
      )}
      <div className="flex justify-end gap-2">
        <Button size="sm" variant="ghost" disabled={busy} onClick={onBack}>
          {destructive ? t("Cancel") : t("Back")}
        </Button>
        <Button
          size="sm"
          variant={destructive ? "danger" : "primary"}
          disabled={busy || preview.unchanged}
          onClick={onConfirm}
        >
          {busy ? t("Saving…") : reviewButton(preview, mode)}
        </Button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The files the actions come from, and the worktree layout in effect.

export function SourcesView({ snapshot }: { snapshot: Snapshot }) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm text-secondary">
        {snapshot.kind === "scratch"
          ? "This session has no project; its actions live in its own folder: "
          : "The actions come from the main checkout: "}
        <span className="font-mono break-all">{snapshot.folder}</span>
      </p>
      <ul aria-label={t("Files")} className="flex flex-col gap-2">
        {snapshot.sources.map((source) => (
          <li key={source.file} className="flex flex-col gap-0.5 rounded-md border border-border p-2 text-sm">
            <span className="flex items-center justify-between gap-2">
              <span className="font-mono">{source.file}</span>
              <Badge
                tone={source.state === "ok" ? "success" : source.state === "absent" ? "neutral" : "danger"}
                size="sm"
              >
                {source.state === "ok"
                  ? "read"
                  : source.state === "absent"
                    ? "absent"
                    : source.state === "broken"
                      ? "broken"
                      : "not read"}
              </Badge>
            </span>
            <span
              className={`text-xs ${source.state === "ok" || source.state === "absent" ? "text-secondary" : "text-danger"}`}
            >
              {sourceNote(source)}
            </span>
          </li>
        ))}
      </ul>
      {snapshot.warnings.length > 0 && (
        <ul aria-label="Warnings" className="flex flex-col gap-1 text-sm text-warning">
          {snapshot.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

function SetupRow({ label, setup }: { label: string; setup: Snapshot["setup"] }) {
  const t = useTranslation();
  if (!setup) return <p className="text-sm text-secondary">{label}: none.</p>;
  return (
    <div className="flex flex-col gap-1 rounded-md border border-border p-2 text-sm">
      <span className="flex items-center justify-between gap-2">
        <span>
          {label} <span className="text-xs text-secondary">from {setup.file}</span>
        </span>
        <Badge tone={setup.approved ? "success" : "warning"} size="sm">
          {setup.approved ? t("approved") : "not approved"}
        </Badge>
      </span>
      <pre className="max-h-24 overflow-auto font-mono text-xs whitespace-pre-wrap">{setup.script}</pre>
    </div>
  );
}

export function LayoutView({ snapshot }: { snapshot: Snapshot }) {
  const t = useTranslation();
  const { worktree } = snapshot;
  return (
    <div className="flex flex-col gap-3">
      {snapshot.layout_error && (
        <p role="alert" className="text-sm text-danger">
          {snapshot.layout_error}
        </p>
      )}
      <SetupRow label="Setup script" setup={snapshot.setup} />
      <SetupRow label="Cleanup script" setup={snapshot.cleanup} />
      {worktree && (
        <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-sm">
          <dt className="text-secondary">Branch prefix</dt>
          <dd className="font-mono">{worktree.branch_prefix}</dd>
          <dt className="text-secondary">Start from</dt>
          <dd className="font-mono">{worktree.start_from ?? "the current branch"}</dd>
          <dt className="text-secondary">Shared paths</dt>
          <dd className="font-mono">{worktree.shared.length > 0 ? worktree.shared.join(", ") : t("none")}</dd>
          <dt className="text-secondary">Sparse checkout</dt>
          <dd className="font-mono">{worktree.sparse.length > 0 ? worktree.sparse.join(", ") : "everything"}</dd>
          <dt className="text-secondary">Submodules</dt>
          <dd className="font-mono">{worktree.submodules}</dd>
        </dl>
      )}
    </div>
  );
}
