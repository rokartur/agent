// The sidebar's dialogs, after T3 Code 0.1.18: `CustomSnoozeDialog.tsx`, `ThreadGroupDialog.tsx`,
// `chat/ThreadWorkspaceDialog.tsx` (Move to project) and the confirmations of `useThreadActions.ts` and `Sidebar.tsx`.
// The bodies are plain views; the dialogs around them keep the state and answer once.
import { Button } from "@rokartur/ui/button";
import { AlertDialog, Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { cn } from "cn";
import { useState, type FormEvent } from "react";
import type { Removal } from "./sidebar-ipc";
import { Icon } from "./icon";
import { customSnoozeUntil, type ThreadGroup } from "./sidebar-model";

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
  const mode = (value: SnoozeForm["mode"], label: string) => (
    <button
      type="button"
      aria-pressed={form.mode === value}
      className="sb-toggle"
      onClick={() => onChange({ ...form, mode: value })}
    >
      {label}
    </button>
  );
  return (
    <div className="sb-dialog-body">
      <div role="group" aria-label="Schedule type" className="sb-toggles">
        {mode("date", "Date and time")}
        {mode("duration", "Duration")}
      </div>
      {form.mode === "date" ? (
        <div className="sb-dialog-row">
          <label className="sb-field">
            <span>Date</span>
            <input
              className="sb-input"
              type="date"
              value={form.date}
              onChange={(event) => onChange({ ...form, date: event.target.value })}
            />
          </label>
          <label className="sb-field">
            <span>Time</span>
            <input
              className="sb-input"
              type="time"
              value={form.time}
              onChange={(event) => onChange({ ...form, time: event.target.value })}
            />
          </label>
        </div>
      ) : (
        <div className="sb-dialog-row">
          <label className="sb-field">
            <span>Snooze for</span>
            <input
              className="sb-input sb-input-number"
              type="number"
              min={1}
              value={Number.isFinite(form.amount) ? form.amount : ""}
              onChange={(event) => onChange({ ...form, amount: Number(event.target.value) })}
            />
          </label>
          <label className="sb-field">
            <span className="sr-only">Unit</span>
            <select
              className="sb-input"
              value={form.unit}
              onChange={(event) => onChange({ ...form, unit: event.target.value as SnoozeForm["unit"] })}
            >
              <option value="minutes">Minutes</option>
              <option value="hours">Hours</option>
              <option value="days">Days</option>
            </select>
          </label>
        </div>
      )}
      {error && (
        <p role="alert" className="sb-error">
          {error}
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
            <DialogHeader title="Custom snooze" description="Choose when snoozed threads return to your inbox." />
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
                  Edit snooze options
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                  Cancel
                </Button>
                <Button type="submit">Snooze</Button>
              </div>
            </DialogBody>
          </form>
        </DialogPopup>
      )}
    </Dialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Thread groups (BAR-58, BAR-59).

export const GROUP_COLORS = ["gray", "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"] as const;

export function groupNameError(name: string) {
  return name.trim() ? null : "Name the group.";
}

export function GroupBody({
  name,
  icon,
  color,
  groups,
  error,
  onChange,
  onPick,
}: {
  name: string;
  icon: string;
  color: string | null;
  /** Groups the thread can join instead of making one. */
  groups: ThreadGroup[];
  error: string | null;
  onChange: (change: { name?: string; icon?: string; color?: string | null }) => void;
  onPick: (group: ThreadGroup) => void;
}) {
  return (
    <div className="sb-dialog-body">
      {groups.length > 0 && (
        <div className="sb-pick-list" role="group" aria-label="Groups">
          {groups.map((group) => (
            <button key={group.id} type="button" className="sb-pick" onClick={() => onPick(group)}>
              <span aria-hidden>{group.icon ?? <Icon name="layers" className="size-3.5" />}</span>
              <span>{group.name}</span>
            </button>
          ))}
        </div>
      )}
      <div className="sb-dialog-row">
        <input
          aria-label="Group icon"
          placeholder="🙂"
          className="sb-input sb-input-icon"
          value={icon}
          maxLength={8}
          onChange={(event) => onChange({ icon: event.target.value })}
        />
        <input
          aria-label="Group name"
          placeholder="Group name"
          className="sb-input sb-grow"
          value={name}
          onChange={(event) => onChange({ name: event.target.value })}
        />
      </div>
      <div role="radiogroup" aria-label="Group color" className="sb-colors">
        {GROUP_COLORS.map((each) => (
          <button
            key={each}
            type="button"
            role="radio"
            aria-checked={color === each}
            aria-label={each}
            data-color={each}
            className={cn("sb-color", color === each && "sb-color-on")}
            onClick={() => onChange({ color: color === each ? null : each })}
          />
        ))}
      </div>
      {error && (
        <p role="alert" className="sb-error">
          {error}
        </p>
      )}
    </div>
  );
}

export type GroupRequest =
  | { kind: "create"; ids: string[] }
  | { kind: "add"; ids: string[] }
  | { kind: "edit"; group: ThreadGroup };

/** Makes a group, picks one to join, or edits one; an empty name is refused. */
export function GroupDialog({
  request,
  groups,
  onSubmit,
  onClose,
}: {
  request: GroupRequest | null;
  groups: ThreadGroup[];
  onSubmit: (group: ThreadGroup, request: GroupRequest) => void;
  onClose: () => void;
}) {
  const editing = request?.kind === "edit" ? request.group : null;
  const [name, setName] = useState(editing?.name ?? "");
  const [icon, setIcon] = useState(editing?.icon ?? "");
  const [color, setColor] = useState<string | null>(editing?.color ?? null);
  const [error, setError] = useState<string | null>(null);
  if (!request) return null;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const problem = groupNameError(name);
    if (problem) {
      setError(problem);
      return;
    }
    onSubmit(
      {
        id: editing?.id ?? crypto.randomUUID(),
        name: name.trim(),
        icon: icon.trim() || null,
        color,
        collapsed: editing?.collapsed ?? false,
      },
      request,
    );
  };
  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogPopup>
        <form onSubmit={submit}>
          <DialogHeader
            title={editing ? "Edit group" : "Add to group"}
            description={editing ? "Change the group's name, icon, and color." : "Threads stay in their current lists."}
          />
          <DialogBody>
            <GroupBody
              name={name}
              icon={icon}
              color={color}
              groups={editing ? [] : groups}
              error={error}
              onChange={(change) => {
                if (change.name !== undefined) setName(change.name);
                if (change.icon !== undefined) setIcon(change.icon);
                if (change.color !== undefined) setColor(change.color);
                setError(null);
              }}
              onPick={(group) => onSubmit(group, request)}
            />
            <div className="sb-dialog-footer">
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit">{editing ? "Save" : "Create group"}</Button>
            </div>
          </DialogBody>
        </form>
      </DialogPopup>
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
  const others = projects.filter((project) => project.path !== from);
  return (
    <div className="sb-dialog-body">
      {others.length === 0 ? (
        <p className="sb-setting-description">Add another project first.</p>
      ) : (
        <div role="radiogroup" aria-label="Projects" className="sb-pick-list">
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
          title="Move to project"
          description="The thread keeps its history and runs its next turn in the project you pick."
        />
        <DialogBody>
          <MoveBody from={request.from} projects={projects} picked={picked} onPick={setPicked} />
          <div className="sb-dialog-footer">
            <Button type="button" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button type="button" disabled={!picked} onClick={() => picked && onMove(request.id, picked)}>
              Move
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
          <DialogHeader title={request.title} description={request.description} />
          <DialogBody>
            {request.trees && (
              <div className="max-h-[45vh] overflow-auto text-sm break-all">
                <p>
                  This also removes the following worktrees and branches. Local changes and ignored files will be lost.
                </p>
                {request.trees.map((tree) => (
                  <section key={tree.id} className="my-2 rounded-md border border-border p-2">
                    <strong>{tree.branch}</strong>
                    <p>{tree.path}</p>
                    {tree.risk.length > 0 && (
                      <>
                        <p>Uncommitted files and unmerged commits</p>
                        <pre className="whitespace-pre-wrap">{tree.risk.join("\n")}</pre>
                      </>
                    )}
                    {tree.ignored.length > 0 && (
                      <>
                        <p>Ignored files and folders</p>
                        <pre className="whitespace-pre-wrap">{tree.ignored.join("\n")}</pre>
                      </>
                    )}
                    {tree.cleanup && (
                      <>
                        <p>Approve and run this cleanup script</p>
                        <pre className="whitespace-pre-wrap">{tree.cleanup}</pre>
                      </>
                    )}
                  </section>
                ))}
              </div>
            )}
            <div className="sb-dialog-footer">
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="button"
                variant={request.destructive ? "danger" : "primary"}
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- a confirmation answers the action that opened it.
                autoFocus={!request.trees}
                onClick={onConfirm}
              >
                {request.action}
              </Button>
            </div>
          </DialogBody>
        </DialogPopup>
      )}
    </AlertDialog>
  );
}
