import { Button } from "@rokartur/ui/button";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import { useRef, useState, type KeyboardEvent } from "react";
import type { PermissionOption_Serialize as PermissionOption } from "./bindings";
import { notify } from "./add-project-toasts";
import { useFieldHeight } from "./field-height";
import { panelCancel } from "./panel-keys";
import { ActivityPill } from "./activity-pill";
import { useTranslation } from "./internationalization";
import { REJECT_WITH_NOTE, usePermissionKeys } from "./permission-keys";
import { ToolPreview } from "./tool-preview";

/** The agent's open permission request, answered with one of its options and, for `agent`, a note. */
export function PermissionCard({
  request,
  onReply,
}: {
  request: { title: string; subagent?: string; options: PermissionOption[]; tool: unknown };
  onReply: (value: unknown) => Promise<unknown>;
}) {
  const t = useTranslation();
  const { options } = request;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [noted, setNoted] = useState<PermissionOption | null>(null);
  const [note, setNote] = useState("");
  const choose = async (optionId: string, note = "") => {
    if (busy) return;
    if (optionId === REJECT_WITH_NOTE && noted === null) return openNote(optionId);
    setError("");
    setBusy(true);
    try {
      await onReply({
        outcome: { outcome: "selected", optionId },
        ...(note.trim() && { _meta: { agent: { note: note.trim() } } }),
      });
      if (options.some((option) => option.id === optionId && option.kind === "reject_once"))
        notify({ type: "warning", title: "Denied " + request.title });
    } catch (error) {
      setError(String(error));
      setBusy(false);
    }
  };
  const openNote = (id: string) => setNoted(options.find((option) => option.id === id) ?? null);
  const panel = usePermissionKeys(options, busy, (id) => void choose(id), openNote);
  const last = useRef<string | null>(null);
  const noteField = useRef<HTMLTextAreaElement>(null);
  useFieldHeight(noteField, note);
  last.current = noted?.id ?? last.current;
  const back = () => {
    setNoted(null);
    requestAnimationFrame(() =>
      panel.current
        ?.querySelector<HTMLElement>(`[data-permission-option="${CSS.escape(last.current ?? "")}"]`)
        ?.focus(),
    );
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
  // The title of a command is often the command itself: shown once, as one.
  const isCommand = rawInput?.command === request.title;
  return (
    // Composite the approval separately while it is visible. Repainting the transcript behind it
    // must not change the antialiased edges of the permission buttons.
    <div
      role="group"
      ref={panel}
      tabIndex={-1}
      aria-label={request.subagent ? request.subagent + " · " + request.title : request.title}
      className="mx-auto flex max-w-full shrink-0 flex-col rounded-[18px] will-change-transform"
    >
      <ActivityPill icon="triangle-alert" iconClass="text-warning" label={t("Waiting for approval")} fixed wide>
        {/* A command taller than this scrolls here, so the answers below it stay on screen. */}
        <div
          data-permission-text=""
          className="mb-2 flex max-h-[min(20rem,40dvh)] flex-col gap-2 overflow-y-auto px-1 text-[13px]/5 break-words"
        >
          <p className={cn("whitespace-pre-wrap", isCommand && "font-mono text-xs/5")}>
            {request.subagent && (
              <strong>
                <bdi>{request.subagent}</bdi> ·{" "}
              </strong>
            )}
            {request.title}
          </p>
          <ToolPreview tool={isCommand ? rest : request.tool} />
        </div>
        {noted ? (
          <div className="flex w-full flex-wrap items-end gap-2" onKeyDown={onNoteKey}>
            <div className="min-w-48 flex-1">
              <Textarea
                ref={noteField}
                autoFocus
                rows={1}
                label={
                  noted.id === REJECT_WITH_NOTE
                    ? "What should the agent do instead?"
                    : `${noted.name || noted.id}: note for the agent`
                }
                value={note}
                disabled={busy}
                onChange={(event) => setNote(event.currentTarget.value)}
                className="field-sizing-content max-h-32 resize-none"
              />
            </div>
            <Button size="sm" variant="secondary" disabled={busy} onClick={back}>
              {t("Back")}
            </Button>
            <Button size="sm" variant="primary" disabled={busy} onClick={() => void choose(noted.id, note)}>
              Send
            </Button>
          </div>
        ) : (
          <div className="activity-pill-choices">
            {options.map((option) => (
              <Button
                key={option.id}
                size="sm"
                data-permission-option={option.id}
                disabled={busy}
                variant="secondary"
                onClick={() => void choose(option.id)}
              >
                {option.name || option.id}
              </Button>
            ))}
          </div>
        )}
        {error && (
          <p role="alert" className="pt-2 text-danger">
            {error}
          </p>
        )}
      </ActivityPill>
    </div>
  );
}
