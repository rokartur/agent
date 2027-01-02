// The parts of the project script editor that take plain props and call nothing; project-settings.tsx wires them to the
// backend. The list follows T3 Code, apps/web/src/components/settings/ProjectActionsList.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.

import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import type { ReactNode } from "react";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { label, useKeyState } from "./keys";
import { never } from "./keys-rules";
import {
  ICONS,
  actionGlyph,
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
import { SettingsRow } from "./settings-layout";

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

const LEVEL = { danger: msg("Danger"), warning: msg("Warning"), info: msg("Note") } as const;
const TONE = { danger: "danger", warning: "warning", info: "neutral" } as const;

// ---------------------------------------------------------------------------------------------------------------
// The list of actions.

const BADGE = "shrink-0 rounded-sm border border-border px-1.5 py-px text-[0.6875rem] leading-4 font-normal text-muted";

/** The rows of a group: every action, then the one that adds another. */
export function ScriptList({
  scripts,
  blocked,
  full,
  busy = false,
  addNote,
  onAdd,
  onEdit,
}: {
  scripts: ScriptView[];
  /** Why nothing can be saved, when that is so. */
  blocked: string | null;
  /** The project holds as many actions as T3 Code's menu shows. */
  full: boolean;
  busy?: boolean;
  /** Where a new action runs. */
  addNote: string;
  onAdd: () => void;
  onEdit: (script: ScriptView) => void;
}) {
  const t = useTranslation();
  const { rules } = useKeyState();
  const reason =
    blocked ?? (full ? t("A project holds at most {max} actions; delete one first.", { max: scripts.length }) : null);
  return (
    <>
      {scripts.length === 0 && <p className="px-3 py-2 text-sm text-muted sm:px-4">{t("No actions configured.")}</p>}
      {scripts.map((script) => {
        const note = approvalNote(script);
        const key = rules.findLast((rule) => rule.command === `script.${script.id}.run` && !never(rule.when));
        return (
          <SettingsRow
            key={`${script.source}:${script.id}`}
            title={
              <span className="flex min-w-0 items-center gap-2">
                <Icon name={actionGlyph(script.icon)} className="size-4 shrink-0 text-muted" />
                <span dir="auto" className="min-w-0 truncate">
                  {script.name}
                </span>
                {script.source && <span className={BADGE}>{script.source}</span>}
                {script.run_on_worktree_create && <span className={BADGE}>{t("setup")}</span>}
                {script.run_on_settle && <span className={BADGE}>{t("on settle")}</span>}
                {script.preview_url && <span className={BADGE}>{t("preview")}</span>}
              </span>
            }
            description={
              <code className="block max-w-full truncate font-mono" title={script.command}>
                {script.command}
              </code>
            }
            status={note && <span className={script.approval?.approved ? undefined : "text-warning"}>{t(note)}</span>}
            control={
              <>
                {key?.stroke && <span className="text-xs text-muted">{label(key.stroke)}</span>}
                <button
                  type="button"
                  aria-label={t("Edit {name}", { name: script.name })}
                  disabled={busy || blocked !== null}
                  className="grid size-6 place-items-center rounded-md text-muted opacity-0 hover:bg-surface-muted hover:text-foreground focus-visible:opacity-100 [[data-slot=settings-row]:focus-within_&]:opacity-100 [[data-slot=settings-row]:hover_&]:opacity-100 pointer-coarse:opacity-100"
                  onClick={() => onEdit(script)}
                >
                  <Icon name="settings" className="size-3.5" />
                </button>
              </>
            }
          />
        );
      })}
      <SettingsRow
        title={
          <span className="inline-flex items-center gap-2">
            <Icon name="plus" className="size-3.5 text-muted" />
            {t("Add action")}
          </span>
        }
        description={addNote}
        status={reason && <span className="text-warning">{reason}</span>}
        control={
          <Button size="sm" variant="secondary" disabled={busy || reason !== null} onClick={onAdd}>
            <Icon name="plus" className="size-3.5" />
            {t("Add")}
          </Button>
        }
      />
    </>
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
  const name = ICONS.find((icon) => icon.id === value)?.label ?? "Play";
  return (
    <Popover>
      <PopoverTrigger
        render={
          <button
            type="button"
            disabled={disabled}
            aria-label={t("Choose icon, now {label}", { label: t(name) })}
            className="grid size-9 shrink-0 place-items-center rounded-md border border-border hover:bg-surface-muted disabled:opacity-50"
          />
        }
      >
        <Icon name={actionGlyph(value)} className="size-4.5" />
      </PopoverTrigger>
      <PopoverContent>
        <ul aria-label={t("Icons")} className="grid grid-cols-3 gap-2">
          {ICONS.map((icon) => (
            <li key={icon.id}>
              <button
                type="button"
                aria-pressed={icon.id === value}
                onClick={() => onChange(icon.id)}
                className="flex w-full flex-col items-center gap-2 rounded-md border border-border px-2 py-2 text-xs hover:bg-surface-muted aria-pressed:bg-surface-muted"
              >
                <Icon name={icon.glyph} className="size-4" />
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
      className={`flex items-center justify-between gap-3 rounded-control border px-3 py-2 text-sm ${disabled ? "opacity-60" : ""}`}
    >
      <span>{label}</span>
      <Switch aria-label={label} checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </div>
  );
}

export function ScriptForm({
  form,
  editing,
  mode,
  problem,
  busy,
  submit,
  onChange,
  onReview,
  onDelete,
  onCancel,
}: {
  form: Form;
  /** The action being edited, null for a new one. */
  editing: ScriptView | null;
  mode: Mode;
  problem: Problem | null;
  busy: boolean;
  /** The words of the button that goes on, where that is not a review. */
  submit?: string;
  onChange: (change: Partial<Form>) => void;
  onReview: () => void;
  onDelete?: () => void;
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
          {t("Shortcut: bind {command} in the keyboard shortcuts. Renaming the action changes its id.", {
            command: `script.${editing.id}.run`,
          })}
        </p>
      )}
      {fields.reason && <p className="text-xs text-secondary">{t(fields.reason)}</p>}
      <Input
        label={t("Preview URL (optional)")}
        placeholder="http://localhost:5173"
        autoComplete="off"
        description={t("Open this URL in the preview when this action runs.")}
        value={form.previewUrl}
        error={error("previewUrl")}
        disabled={lock}
        onChange={(event) => onChange({ previewUrl: event.target.value })}
      />
      <SwitchRow
        label={t("Run automatically on worktree creation")}
        checked={form.runOnWorktreeCreate}
        disabled={lock}
        onChange={(runOnWorktreeCreate) => onChange({ runOnWorktreeCreate })}
      />
      <SwitchRow
        label={t("Wait for it to finish before the agent starts")}
        checked={form.waitForSetup}
        disabled={lock || !form.runOnWorktreeCreate}
        onChange={(waitForSetup) => onChange({ waitForSetup })}
      />
      <SwitchRow
        label={t("Run in the thread's worktree when the thread settles")}
        checked={form.runOnSettle}
        disabled={lock}
        onChange={(runOnSettle) => onChange({ runOnSettle })}
      />
      <SwitchRow
        label={t("Stop this action when the thread settles")}
        checked={form.stopOnSettle}
        disabled={lock}
        onChange={(stopOnSettle) => onChange({ stopOnSettle })}
      />
      <SwitchRow
        label={t("Open preview automatically when this action runs")}
        checked={form.autoOpenPreview}
        disabled={lock || form.previewUrl.trim() === ""}
        onChange={(autoOpenPreview) => onChange({ autoOpenPreview })}
      />
      {(form.runOnWorktreeCreate || form.runOnSettle) && (
        <p className="text-xs text-secondary">
          {t(
            "Saving does not run this action and does not approve it. A script that runs by itself waits for you to approve its exact text.",
          )}
        </p>
      )}
      {problem?.field === "form" && (
        <p role="alert" className="text-sm text-danger">
          {problem.message}
        </p>
      )}
      <DialogFooter>
        {onDelete && (
          <Button type="button" variant="ghost" disabled={busy} className="me-auto text-danger" onClick={onDelete}>
            {t("Delete")}
          </Button>
        )}
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" disabled={busy}>
          {busy ? t("Checking…") : (submit ?? (mode.kind === "add" ? t("Review new action") : t("Review changes")))}
        </Button>
      </DialogFooter>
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
          ? t("Delete “{name}”?", { name })
          : preview.unchanged
            ? t("Nothing differs from the file now.")
            : preview.creates_file
              ? t("This creates {file}.", { file: preview.file })
              : t("This changes {file}.", { file: preview.file })}{" "}
        <span className="text-secondary">{t("Nothing is written until you confirm.")}</span>
      </p>
      <p className="font-mono text-xs break-all text-secondary">{preview.path}</p>
      {preview.diff.length > 0 && (
        <div
          role="group"
          aria-label={t("Changes to {file}", { file: preview.file })}
          className="max-h-72 overflow-auto rounded-control border bg-background p-2 font-mono text-xs"
        >
          {preview.diff.map((line, at) => {
            const { mark, label } = diffMark(line);
            return (
              <div
                key={at}
                className={`flex gap-2 whitespace-pre-wrap ${line.kind === "add" ? "text-success" : line.kind === "remove" ? "text-danger" : "text-secondary"}`}
              >
                <span aria-hidden>{mark}</span>
                <span className="sr-only">{t(label)}: </span>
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
                {t(LEVEL[effect.level])}
              </Badge>
              <span className="min-w-0 flex-1">{effect.text}</span>
            </li>
          ))}
        </ul>
      )}
      <DialogFooter>
        <Button variant="secondary" disabled={busy} onClick={onBack}>
          {destructive ? t("Cancel") : t("Back")}
        </Button>
        <Button variant={destructive ? "danger" : "primary"} disabled={busy || preview.unchanged} onClick={onConfirm}>
          {busy ? t("Saving…") : t(reviewButton(preview, mode))}
        </Button>
      </DialogFooter>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The files the actions come from, and the worktree layout in effect.

export function SourcesView({ snapshot }: { snapshot: Snapshot }) {
  const t = useTranslation();
  return (
    <>
      {snapshot.sources.map((source) => (
        <SettingsRow
          key={source.file}
          title={source.file}
          description={
            <span className={source.state === "ok" || source.state === "absent" ? undefined : "text-danger"}>
              {sourceNote(source, t)}
            </span>
          }
          control={
            <Badge
              tone={source.state === "ok" ? "success" : source.state === "absent" ? "neutral" : "danger"}
              size="sm"
            >
              {source.state === "ok"
                ? t("read")
                : source.state === "absent"
                  ? t("absent")
                  : source.state === "broken"
                    ? t("broken")
                    : t("not read")}
            </Badge>
          }
        />
      ))}
      <p className="settings-note py-2.5">
        {snapshot.kind === "scratch"
          ? t("This thread has no project; its actions live in its own folder:")
          : t("The actions come from the main checkout:")}{" "}
        <span className="break-all">{snapshot.folder}</span>
        {snapshot.warnings.map((warning) => (
          <span key={warning} className="mt-1 block text-warning">
            {warning}
          </span>
        ))}
      </p>
    </>
  );
}

/** The worktree settings in effect, from every layer. */
export function LayoutView({ worktree }: { worktree: NonNullable<Snapshot["worktree"]> }) {
  const t = useTranslation();
  return (
    <dl className="settings-block grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-xs">
      <dt className="text-muted">{t("Branch prefix")}</dt>
      <dd className="font-mono">{worktree.branch_prefix}</dd>
      <dt className="text-muted">{t("Start from")}</dt>
      <dd className="font-mono">{worktree.start_from ?? t("the current branch")}</dd>
      <dt className="text-muted">{t("Shared paths")}</dt>
      <dd className="font-mono">{worktree.shared.length > 0 ? worktree.shared.join(", ") : t("none")}</dd>
      <dt className="text-muted">{t("Sparse checkout")}</dt>
      <dd className="font-mono">{worktree.sparse.length > 0 ? worktree.sparse.join(", ") : t("everything")}</dd>
      <dt className="text-muted">{t("Submodules")}</dt>
      <dd className="font-mono">{worktree.submodules}</dd>
    </dl>
  );
}
