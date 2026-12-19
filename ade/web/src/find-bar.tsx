import type { RefObject } from "react";
import { IconButton } from "./icon";

/** A find field over a view: Enter steps to the next match, shift+Enter back, Escape closes. */
export function FindBar({
  label,
  inputRef,
  query,
  count,
  onQuery,
  onStep,
  onClose,
}: {
  label: string;
  inputRef: RefObject<HTMLInputElement | null>;
  query: string;
  count: string;
  onQuery: (query: string) => void;
  onStep: (by: number) => void;
  onClose: () => void;
}) {
  return (
    <div
      role="search"
      className="absolute top-2 right-4 flex items-center gap-1 rounded-lg border border-border bg-surface p-1 shadow-md"
      onKeyDown={(event) => {
        if (event.key === "Escape") onClose();
        else if (event.key === "Enter" && event.target === inputRef.current) onStep(event.shiftKey ? -1 : 1);
        else return;
        event.preventDefault();
      }}
    >
      <input
        ref={inputRef}
        aria-label={label}
        placeholder={label}
        value={query}
        onChange={(event) => onQuery(event.target.value)}
        className="w-[200px] bg-transparent px-2 text-[13px] outline-none"
      />
      <span aria-live="polite" className="w-[72px] text-xs text-secondary">
        {count}
      </span>
      <IconButton label="Previous match" icon="chevron-up" onClick={() => onStep(-1)} />
      <IconButton label="Next match" icon="chevron-down" onClick={() => onStep(1)} />
      <IconButton label="Close find" icon="close" onClick={onClose} />
    </div>
  );
}
