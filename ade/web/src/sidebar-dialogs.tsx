// The sidebar's dialogs, after T3 Code 0.1.18: `CustomSnoozeDialog.tsx`,
// `chat/ThreadWorkspaceDialog.tsx` (Move to project) and the confirmations of `useThreadActions.ts` and `Sidebar.tsx`.
// The bodies are plain views; the dialogs around them keep the state and answer once.
import { Button } from "@rokartur/ui/button";
import { AlertDialog, Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useState, type FormEvent } from "react";
import { ChoiceSelect } from "./choice-select";
import { DateInput } from "./date-field";
import { DialogFooter } from "./dialog-footer";
import { msg, useTranslation, type MessageValues } from "./internationalization";
import type { Removal } from "./sidebar-ipc";
import { Icon } from "./icon";
import { SlidingFill } from "./sliding-fill";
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
  const mode = (value: SnoozeForm["mode"], label: string) => (
    <button
      type="button"
      data-key={value}
      aria-pressed={form.mode === value}
      className="sb-toggle"
      onClick={() => onChange({ ...form, mode: value })}
    >
      {label}
    </button>
  );
  const step = (by: number) => onChange({ ...form, amount: Math.max(0, (form.amount || 0) + by) });
  return (
    <div className="sb-dialog-body">
      <div role="group" aria-label={t("Schedule type")} className="sb-toggles relative isolate">
        <SlidingFill of={form.mode} className="sb-toggle-on" />
        {mode("date", t("Date and time"))}
        {mode("duration", t("Duration"))}
      </div>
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
          <div className="sb-field">
            <label htmlFor="snooze-amount">{t("Snooze for")}</label>
            <div className="sb-input sb-stepper">
              <button type="button" aria-label={t("Decrease duration")} onClick={() => step(-1)}>
                <Icon name="dash" className="size-3.5" />
              </button>
              <input
                id="snooze-amount"
                required
                type="number"
                min={0}
                step="any"
                value={Number.isFinite(form.amount) ? form.amount : ""}
                onChange={(event) => onChange({ ...form, amount: event.target.valueAsNumber })}
              />
              <button type="button" aria-label={t("Increase duration")} onClick={() => step(1)}>
                <Icon name="plus" className="size-3.5" />
              </button>
            </div>
          </div>
          <div className="sb-field">
            <span>{t("Unit")}</span>
            <ChoiceSelect
              className="h-8 min-h-8 w-full"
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
        <DialogPopup className="w-[min(100%-2rem,28rem)]">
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
              <DialogFooter>
                <Button type="button" variant="ghost" className="sb-dialog-aside" onClick={onEditOptions}>
                  <Icon name="settings-2" className="size-4" />
                  {t("Edit snooze options")}
                </Button>
                <Button type="button" variant="secondary" onClick={onClose}>
                  {t("Cancel")}
                </Button>
                <Button type="submit">{t("Snooze")}</Button>
              </DialogFooter>
            </DialogBody>
          </form>
        </DialogPopup>
      )}
    </Dialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Confirmations (BAR-25, BAR-40, BAR-42).

export type ConfirmKind = "unpin" | "unpin-group" | "archive" | "delete";
export type Confirmation = {
  title: string;
  /** What stands for the places in `title`. */
  values?: MessageValues;
  description: string;
  action: string;
  destructive: boolean;
  trees?: Removal[];
};

/** What T3 Code asks before an unpin, an archive or a delete, for one thread or several. */
export function confirmation(kind: ConfirmKind, titles: string[]): Confirmation {
  const one = titles.length === 1;
  const values = { title: titles[0]!, count: titles.length };
  switch (kind) {
    case "unpin":
      return {
        title: one ? msg('Unpin thread "{title}"?') : msg("Unpin {count} threads?"),
        values,
        description: one
          ? msg("This will move the thread out of your pinned section.")
          : msg("This will move these threads out of your pinned section."),
        action: msg("Unpin"),
        destructive: false,
      };
    case "unpin-group":
      return {
        title: msg('Unpin group "{title}"?'),
        values,
        description: msg("This will move the group's threads out of your pinned section."),
        action: msg("Unpin"),
        destructive: false,
      };
    case "archive":
      return {
        title: one ? msg('Archive thread "{title}"?') : msg("Archive {count} threads?"),
        values,
        description: msg("Archived threads leave the sidebar and search. Unarchive brings them back."),
        action: msg("Archive|button"),
        destructive: false,
      };
    case "delete":
      return {
        title: one ? msg('Delete thread "{title}"?') : msg("Delete {count} threads?"),
        values,
        description: one
          ? msg("This permanently clears conversation history for this thread.")
          : msg("This permanently clears conversation history for these threads."),
        action: msg("Delete"),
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
          <DialogHeader title={t(request.title, request.values)} description={t(request.description)} />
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
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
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
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      )}
    </AlertDialog>
  );
}
