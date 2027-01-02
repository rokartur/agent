import { Button } from "@rokartur/ui/button";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import { useRef, useState, type KeyboardEvent } from "react";
import type { PermissionOption_Serialize as PermissionOption } from "./bindings";
import { notify } from "./add-project-toasts";
import { ApprovalActions } from "./approval-actions";
import { approvalLabel, REJECT_WITH_NOTE } from "./approval-options";
import { createPressGuard } from "./composer-mouse";
import { useFieldHeight } from "./field-height";
import { ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import { panelCancel } from "./panel-keys";
import { usePermissionKeys } from "./permission-keys";
import { ToolPreview } from "./tool-preview";

/** The answers go out of sight as soon as one is sent, and come back when it did not arrive. */
const ANSWERS = "transition-opacity duration-(--duration-instant)";

/** The agent's open permission request at its row of the thread, as T3 Code's TimelinePendingApprovalRow, answered with
 * one of its options and, for `agent`, a note. */
export function PermissionCard({
  request,
  onReply,
  onFeedback,
}: {
  request: { title: string; subagent?: string; options: PermissionOption[]; tool: unknown };
  /** Null once the agent that asked is gone: nobody would hear an answer. */
  onReply: ((value: unknown) => Promise<unknown>) | null;
  /** Goes to the composer, whose next message declines the request with what it says. */
  onFeedback: () => void;
}) {
  const t = useTranslation();
  const { options } = request;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [noted, setNoted] = useState<PermissionOption | null>(null);
  const [note, setNote] = useState("");
  // The card may open under a double click whose first press answered the request before it.
  const [presses] = useState(createPressGuard);
  const choose = async (optionId: string, note = "") => {
    if (busy || !onReply) return;
    if (optionId === REJECT_WITH_NOTE) return onFeedback();
    setError("");
    setBusy(true);
    try {
      await onReply({
        outcome: { outcome: "selected", optionId },
        ...(note.trim() && { _meta: { agent: { note: note.trim() } } }),
      });
      if (options.some((option) => option.id === optionId && option.kind === "reject_once"))
        notify({ type: "warning", title: t("Denied {title}", { title: request.title }) });
    } catch (error) {
      setError(String(error));
      setBusy(false);
    }
  };
  const openNote = (id: string) => {
    if (id === REJECT_WITH_NOTE) onFeedback();
    else setNoted(options.find((option) => option.id === id) ?? null);
  };
  const panel = usePermissionKeys(options, busy || !onReply, (id) => void choose(id), openNote);
  const last = useRef<string | null>(null);
  const noteField = useRef<HTMLTextAreaElement>(null);
  useFieldHeight(noteField, note);
  last.current = noted?.id ?? last.current;
  const back = () => {
    setNoted(null);
    requestAnimationFrame(() => {
      const option = panel.current?.querySelector<HTMLElement>(
        `[data-permission-option="${CSS.escape(last.current ?? "")}"]`,
      );
      // An answer of the menu has no button to go back to.
      (option ?? panel.current)?.focus();
    });
  };
  const onNoteKey = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.key === "Escape" || panelCancel(event.nativeEvent)) {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) back();
      return;
    }
    if (!(event.target instanceof HTMLTextAreaElement)) return;
    const breaks = event.key === "Enter" ? event.altKey : event.ctrlKey && event.key.toLowerCase() === "j";
    if (breaks) {
      event.preventDefault();
      document.execCommand("insertText", false, "\n");
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      if (!event.repeat && noted) void choose(noted.id, note);
    }
  };
  const { rawInput, ...rest } = (request.tool ?? {}) as { rawInput?: { command?: unknown } };
  const command = typeof rawInput?.command === "string" ? rawInput.command : undefined;
  return (
    <div
      role="group"
      ref={panel}
      tabIndex={-1}
      data-find-ignore=""
      data-permission-card=""
      aria-label={request.subagent ? request.subagent + " · " + request.title : request.title}
      onMouseDownCapture={(event) => presses.press(event.detail, "card")}
      onClickCapture={(event) => {
        if (!presses.isStale(event.detail, "card")) return;
        event.preventDefault();
        event.stopPropagation();
      }}
      className="my-1.5 flex min-w-0 flex-col gap-2.5 rounded-panel border border-border/60 bg-surface-raised p-3 text-xs outline-none"
    >
      <div className="flex min-w-0 items-start gap-2">
        <ToolbarGlyph name="shield" className="mt-0.5 size-4 shrink-0 text-warning" />
        <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
          <span className="min-w-0 text-sm font-medium text-foreground wrap-anywhere">
            {t(approvalLabel(request.tool))}
          </span>
          {request.subagent && <bdi className="min-w-0 truncate text-secondary">{request.subagent}</bdi>}
        </div>
      </div>
      {/* A command taller than this scrolls here, so the answers under it stay on screen. */}
      <div
        data-permission-text=""
        className="flex max-h-[min(20rem,40dvh)] min-w-0 flex-col gap-2 overflow-y-auto rounded-control border border-border bg-background px-2.5 py-2 select-text"
      >
        <p
          className={cn(
            "leading-5 whitespace-pre-wrap wrap-anywhere",
            command ? "font-mono text-foreground" : "text-secondary",
          )}
        >
          {command ?? request.title}
        </p>
        <ToolPreview tool={command ? rest : request.tool} />
      </div>
      {/* The title of a command is often the command itself: shown once. */}
      {command && command !== request.title && (
        <p className="text-secondary select-text wrap-anywhere">{request.title}</p>
      )}
      {!onReply ? (
        <p className="text-warning">{t("Provider process is gone. Interrupt or restart the run to respond.")}</p>
      ) : noted ? (
        <div className="flex w-full flex-wrap items-end gap-2" onKeyDown={onNoteKey}>
          <div className="min-w-48 flex-1">
            <Textarea
              ref={noteField}
              autoFocus
              rows={1}
              label={t("{option}: note for the agent", { option: t(noted.name || noted.id) })}
              value={note}
              disabled={busy}
              onChange={(event) => setNote(event.currentTarget.value)}
              className="field-sizing-content max-h-32 resize-none"
            />
          </div>
          <div className={cn("flex gap-2", ANSWERS, busy && "opacity-0")}>
            <Button size="sm" variant="secondary" disabled={busy} onClick={back}>
              {t("Back")}
            </Button>
            <Button size="sm" variant="primary" disabled={busy} onClick={() => void choose(noted.id, note)}>
              {t("Send")}
            </Button>
          </div>
        </div>
      ) : (
        <div className={cn(ANSWERS, busy && "opacity-0")}>
          <ApprovalActions options={options} disabled={busy} onChoose={(id) => void choose(id)} />
        </div>
      )}
      {error && (
        <p role="alert" className="text-danger wrap-anywhere">
          {error}
        </p>
      )}
    </div>
  );
}
