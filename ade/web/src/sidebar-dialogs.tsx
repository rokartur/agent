// The sidebar's dialogs, after T3 Code 0.1.18: `CustomSnoozeDialog.tsx`,
// `chat/ThreadWorkspaceDialog.tsx` (Move to project) and the confirmations of `useThreadActions.ts` and `Sidebar.tsx`.
// The bodies are plain views; the dialogs around them keep the state and answer once.
import { Button } from "@rokartur/ui/button";
import { AlertDialog, Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { cn } from "cn";
import { useState, type FormEvent } from "react";
import { ChoiceSelect } from "./choice-select";
import { DateInput } from "./date-field";
import { useTranslation } from "./internationalization";
import type { Removal } from "./sidebar-ipc";
import { Icon } from "./icon";
import { customSnoozeUntil, SNOOZE_UNITS } from "./sidebar-model";

// ---------------------------------------------------------------------------------------------------------------
// Custom snooze (BAR-38).

export type SnoozeForm = {
  mode: "date" | "duration";
  date: string;
  time: string;
  amount: number;
  unit: "minutes" | "hours" | "days";
};

const pad = (value: number) => String(value).padStart(2, "0");
const dateField = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

/** The form as it opens: tomorrow at nine, or two hours from now. */
export function defaultSnoozeForm(now: Date): SnoozeForm {
  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return { mode: "date", date: dateField(tomorrow), time: "09:00", amount: 2, unit: "hours" };
}

export function customSnoozeChoice(form: SnoozeForm, now: Date) {
  return customSnoozeUntil(
    form.mode === "date"
      ? { kind: "date", date: form.date, time: form.time }
      : { kind: "duration", amount: form.amount, unit: form.unit },
    now,
  );
}

export function CustomSnoozeBody({
  form,
  error,
  onChange,
}: {
  form: SnoozeForm;
  error: string | null;
  onChange: (form: SnoozeForm) => void;
}) {
  const t = useTranslation();
  return (
    <div className="sb-dialog-body">
      <SegmentedControlRoot
        label={t("Schedule type")}
        options={[
          { value: "date", label: t("Date and time") },
          { value: "duration", label: t("Duration") },
        ]}
        value={form.mode}
        onValueChange={(mode) => onChange({ ...form, mode: mode === "date" ? "date" : "duration" })}
        className="self-start"
      >
        <SegmentedControlList />
      </SegmentedControlRoot>
      {form.mode === "date" ? (
        <div className="sb-dialog-row">
          <div className="sb-field">
            <span>{t("Date")}</span>
            <DateInput
              className="sb-input field"
              kind="date"
              label={t("Date")}
              value={form.date}
              onChange={(date) => onChange({ ...form, date })}
            />
          </div>
          <div className="sb-field">
            <span>{t("Time")}</span>
            <DateInput
              className="sb-input field"
              kind="time"
              label={t("Time")}
              value={form.time}
              onChange={(time) => onChange({ ...form, time })}
            />
          </div>
        </div>
      ) : (
        <div className="sb-dialog-row">
          <label className="sb-field">
            <span>{t("Snooze for")}</span>
            <input
              className="sb-input field"
              type="number"
              min={1}
              value={Number.isFinite(form.amount) ? form.amount : ""}
              onChange={(event) => onChange({ ...form, amount: event.target.valueAsNumber })}
            />
          </label>
          <div className="sb-field justify-end">
            <ChoiceSelect
              label={t("Unit")}
              value={form.unit}
              options={SNOOZE_UNITS.map(({ value, label }) => ({ value, label: t(label) }))}
              onChange={(unit) => onChange({ ...form, unit })}
            />
          </div>
        </div>
      )}
      {error && (
        <p role="alert" className="sb-error">
          {t(error)}
        </p>
      )}
    </div>
  );
}

/** Asks for a wake time; `onSnooze` gets the ISO time, or nothing happens on Cancel. */
export function CustomSnoozeDialog({
  open,
  onSnooze,
  onClose,
  onEditOptions,
}: {
  open: boolean;
  onSnooze: (until: string) => void;
  onClose: () => void;
  onEditOptions: () => void;
}) {
  const t = useTranslation();
  const [form, setForm] = useState<SnoozeForm>(() => defaultSnoozeForm(new Date()));
  const [error, setError] = useState<string | null>(null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const choice = customSnoozeChoice(form, new Date());
    if ("error" in choice) {
      setError(choice.error);
      return;
    }
    setError(null);
    onSnooze(choice.until);
  };
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      {open && (
        <DialogPopup>
          <form onSubmit={submit}>
            <DialogHeader
              title={t("Custom snooze")}
              description={t("Choose when snoozed threads return to your inbox.")}
            />
            <DialogBody>
              <CustomSnoozeBody
                form={form}
                error={error}
                onChange={(next) => {
                  setForm(next);
                  setError(null);
                }}
              />
              <div className="sb-dialog-footer">
                <Button type="button" variant="ghost" className="sb-dialog-aside" onClick={onEditOptions}>
                  <Icon name="settings-2" className="size-4" />
                  {t("Edit snooze options")}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                  {t("Cancel")}
                </Button>
                <Button type="submit">{t("Snooze")}</Button>
              </div>
            </DialogBody>
          </form>
        </DialogPopup>
      )}
    </Dialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Move to project (BAR-53, BAR-57).

export type ProjectChoice = { name: string; path: string };

export function MoveBody({
  from,
  projects,
  picked,
  onPick,
}: {
  from: string;
  projects: ProjectChoice[];
  picked: string | null;
  onPick: (path: string) => void;
}) {
  const t = useTranslation();
  const others = projects.filter((project) => project.path !== from);
  return (
    <div className="sb-dialog-body">
      {others.length === 0 ? (
        <p className="sb-setting-description">{t("Add another project first.")}</p>
      ) : (
        <div role="radiogroup" aria-label={t("Projects")} className="sb-pick-list">
          {others.map((project) => (
            <button
              key={project.path}
              type="button"
              role="radio"
              aria-checked={picked === project.path}
              className={cn("sb-pick", picked === project.path && "sb-pick-on")}
              onClick={() => onPick(project.path)}
            >
              <span className="sb-pick-name">{project.name}</span>
              <span className="sb-pick-path">{project.path}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function MoveDialog({
  request,
  projects,
  onMove,
  onClose,
}: {
  request: { id: string; from: string; to: string | null } | null;
  projects: ProjectChoice[];
  onMove: (id: string, project: string) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [picked, setPicked] = useState<string | null>(request?.to ?? null);
  if (!request) return null;
  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogPopup>
        <DialogHeader
          title={t("Move to project")}
          description={t("The thread keeps its history and runs its next turn in the project you pick.")}
        />
        <DialogBody>
          <MoveBody from={request.from} projects={projects} picked={picked} onPick={setPicked} />
          <div className="sb-dialog-footer">
            <Button type="button" variant="ghost" onClick={onClose}>
              {t("Cancel")}
            </Button>
            <Button type="button" disabled={!picked} onClick={() => picked && onMove(request.id, picked)}>
              {t("Move")}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Confirmations (BAR-25, BAR-40, BAR-42).

export type ConfirmKind = "unpin" | "unpin-group" | "archive" | "delete";
export type Confirmation = {
  title: string;
  description: string;
  action: string;
  destructive: boolean;
  trees?: Removal[];
};

/** What T3 Code asks before an unpin, an archive or a delete, for one thread or several. */
export function confirmation(kind: ConfirmKind, titles: string[]): Confirmation {
  const one = titles.length === 1;
  switch (kind) {
    case "unpin":
      return {
        title: one ? `Unpin thread "${titles[0]}"?` : `Unpin ${titles.length} threads?`,
        description: one
          ? "This will move the thread out of your pinned section."
          : "This will move these threads out of your pinned section.",
        action: "Unpin",
        destructive: false,
      };
    case "unpin-group":
      return {
        title: `Unpin group "${titles[0]}"?`,
        description: "This will move the group's threads out of your pinned section.",
        action: "Unpin",
        destructive: false,
      };
    case "archive":
      return {
        title: one ? `Archive thread "${titles[0]}"?` : `Archive ${titles.length} threads?`,
        description: "Archived threads leave the sidebar and search. Unarchive brings them back.",
        action: "Archive",
        destructive: false,
      };
    case "delete":
      return {
        title: one ? `Delete thread "${titles[0]}"?` : `Delete ${titles.length} threads?`,
        description: one
          ? "This permanently clears conversation history for this thread."
          : "This permanently clears conversation history for these threads.",
        action: "Delete",
        destructive: true,
      };
  }
}

export function ConfirmDialog({
  request,
  onConfirm,
  onClose,
}: {
  request: Confirmation | null;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  // An alert dialog (role="alertdialog"): the question waits for an answer, and a press outside does not dismiss it.
  return (
    <AlertDialog
      open={request !== null}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      {request && (
        <DialogPopup>
          <DialogHeader title={request.title} description={t(request.description)} />
          <DialogBody>
            {request.trees && (
              <div className="max-h-[45vh] overflow-auto text-sm break-all">
                <p>
                  {t(
                    "This also removes the following worktrees and branches. Local changes and ignored files will be lost.",
                  )}
                </p>
                {request.trees.map((tree) => (
                  <section key={tree.id} className="my-2 rounded-control border border-border bg-surface p-2">
                    <strong>{tree.branch}</strong>
                    <p>{tree.path}</p>
                    {tree.risk.length > 0 && (
                      <>
                        <p>{t("Uncommitted files and unmerged commits")}</p>
                        <pre className="whitespace-pre-wrap">{tree.risk.join("\n")}</pre>
                      </>
                    )}
                    {tree.ignored.length > 0 && (
                      <>
                        <p>{t("Ignored files and folders")}</p>
                        <pre className="whitespace-pre-wrap">{tree.ignored.join("\n")}</pre>
                      </>
                    )}
                    {tree.cleanup && (
                      <>
                        <p>{t("Approve and run this cleanup script")}</p>
                        <pre className="whitespace-pre-wrap">{tree.cleanup}</pre>
                      </>
                    )}
                  </section>
                ))}
              </div>
            )}
            <div className="sb-dialog-footer">
              <Button type="button" variant="ghost" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button
                type="button"
                variant={request.destructive ? "danger-solid" : "primary"}
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- a confirmation answers the action that opened it.
                autoFocus={!request.trees}
                onClick={onConfirm}
              >
                {t(request.action)}
              </Button>
            </div>
          </DialogBody>
        </DialogPopup>
      )}
    </AlertDialog>
  );
}
