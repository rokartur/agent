import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useId, useRef, useState } from "react";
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
        <DialogHeader title="Rewind to a prompt" description="Choose a prompt to review what will be removed." />
        <DialogBody>
          <div
            ref={list}
            role="listbox"
            aria-label="Prompts"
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
              {rows.getVirtualItems().map(({ index, start }) => (
                <button
                  type="button"
                  key={index}
                  id={id + index}
                  role="option"
                  aria-selected={index === active}
                  tabIndex={-1}
                  className="absolute inset-x-0 top-0 h-10 truncate rounded-md px-2 text-start text-sm hover:bg-surface-muted aria-selected:bg-surface-muted"
                  style={{ transform: `translateY(${start}px)` }}
                  onClick={() => pick(index)}
                >
                  {prompts[prompts.length - 1 - index] || "Attachment"}
                </button>
              ))}
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
