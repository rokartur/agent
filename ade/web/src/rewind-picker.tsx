import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { RowLight } from "@rokartur/ui/row-light";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useId, useRef, useState } from "react";
import type { RewindScope } from "./bindings";
import { useTranslation } from "./internationalization";
import { composing } from "./keys";

export function RewindPicker({
  prompts,
  choose,
  close,
}: {
  prompts: string[];
  choose: (target: { nth: number; expected: string }) => void;
  close: () => void;
}) {
  const t = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  const id = useId();
  // Most recent first. Keep the original ordinal for the CLI's stale prompt check.
  const [active, select] = useState(0);
  const rows = useVirtualizer({
    count: prompts.length,
    getScrollElement: () => list.current,
    estimateSize: () => 40,
    overscan: 5,
  });
  const pick = (index: number) => {
    const nth = prompts.length - 1 - index;
    choose({ nth, expected: prompts[nth] });
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) close();
      }}
    >
      <DialogPopup initialFocus={() => list.current}>
        <DialogHeader
          title={t("Rewind to a prompt")}
          description={t("Choose a prompt to review what will be removed.")}
        />
        <DialogBody>
          <div
            ref={list}
            role="listbox"
            aria-label={t("Prompts")}
            tabIndex={0}
            aria-activedescendant={id + active}
            className="max-h-[50vh] overflow-auto"
            onKeyDown={(event) => {
              if (composing(event.nativeEvent) || event.altKey || event.metaKey || event.ctrlKey) return;
              if (event.key === "Enter") {
                event.preventDefault();
                if (!event.repeat) pick(active);
                return;
              }
              const next =
                event.key === "ArrowDown"
                  ? active + 1
                  : event.key === "ArrowUp"
                    ? active - 1
                    : event.key === "Home"
                      ? 0
                      : event.key === "End"
                        ? prompts.length - 1
                        : null;
              if (next === null) return;
              event.preventDefault();
              const index = Math.max(0, Math.min(prompts.length - 1, next));
              select(index);
              rows.scrollToIndex(index, { align: "auto" });
            }}
          >
            <div className="relative" style={{ height: rows.getTotalSize() }}>
              <RowLight className="rounded-control" />
              {rows.getVirtualItems().map(({ index, start }) => (
                <button
                  type="button"
                  key={index}
                  id={id + index}
                  role="option"
                  aria-selected={index === active}
                  data-highlighted={index === active ? "" : undefined}
                  tabIndex={-1}
                  className="absolute inset-x-0 h-10 truncate rounded-control px-2 text-start text-sm hover:bg-hover"
                  style={{ top: start }}
                  onClick={() => pick(index)}
                >
                  {prompts[prompts.length - 1 - index] || t("Attachment")}
                </button>
              ))}
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** What to do from `prompt` on: the terminal's four choices of /rewind. */
export function RewindDialog({
  prompt,
  problem,
  busy,
  close,
  stop,
  restore,
}: {
  prompt: string;
  problem: string;
  busy: boolean;
  close: () => void;
  /** Ends a summary the model still writes. */
  stop: () => void;
  restore: (scope: RewindScope) => void;
}) {
  const t = useTranslation();
  const [chosen, choose] = useState<RewindScope>();
  const run = (scope: RewindScope) => {
    choose(scope);
    restore(scope);
  };
  const summarizing = busy && chosen === "summary";
  const cancel = summarizing ? stop : close;
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && (!busy || summarizing)) cancel();
      }}
    >
      <DialogPopup size="lg">
        <DialogHeader
          title={t("Rewind session")}
          description={t(
            "Remove this prompt and everything after it. The prompt will return to the composer. You can also keep the conversation and revert only the files, or replace it from here with a summary.",
          )}
        />
        <DialogBody>
          <p className="mb-3 line-clamp-3 text-sm break-words">{prompt}</p>
          <p className="mb-4 text-sm text-secondary">{t("Restoring files keeps any later edits to those files.")}</p>
          {problem && (
            <p role="alert" className="text-sm text-danger">
              {problem}
            </p>
          )}
          {summarizing && (
            <p role="status" className="mb-3 text-sm text-secondary">
              {t("Summarizing…")}
            </p>
          )}
          <div className="flex flex-wrap justify-end gap-2">
            <Button size="sm" disabled={busy && !summarizing} variant="ghost" onClick={cancel}>
              {t("Cancel")}
            </Button>
            <Button size="sm" disabled={busy} variant="secondary" onClick={() => run("summary")}>
              {t("Summarize from here")}
            </Button>
            <Button size="sm" disabled={busy} variant="secondary" onClick={() => run("code")}>
              {t("Revert only files")}
            </Button>
            <Button size="sm" disabled={busy} variant="secondary" onClick={() => run("conversation")}>
              {t("Revert and keep changes")}
            </Button>
            <Button size="sm" disabled={busy} variant="primary" onClick={() => run("both")}>
              {t("Revert files too")}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
