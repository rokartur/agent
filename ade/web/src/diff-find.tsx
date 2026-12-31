import { Button } from "@rokartur/ui/button";
import { useEffect, useRef } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { titledKey } from "./key-title";
import type { DiffSearchMatch } from "./review-model";

type DiffFindBarProps = {
  query: string;
  onQueryChange: (query: string) => void;
  matches: DiffSearchMatch[];
  activeIndex: number;
  onStep: (delta: 1 | -1) => void;
  onClose: () => void;
};

/** Accessible Find-in-Diff bar (`mod+f`): case-insensitive match navigation across loaded diff hunks. */
export function DiffFindBar({ query, onQueryChange, matches, activeIndex, onStep, onClose }: DiffFindBarProps) {
  const t = useTranslation();
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const current = matches.length > 0 ? matches[activeIndex % matches.length] : null;
  const counter =
    query.trim().length === 0
      ? ""
      : matches.length === 0
        ? "0 matches"
        : `${(activeIndex % matches.length) + 1}/${matches.length}`;

  return (
    <div
      role="search"
      aria-label="Find in diff"
      className="flex flex-none items-center gap-1.5 border-b border-border bg-surface px-3 py-1.5 text-xs"
    >
      <Icon name="search" className="size-3.5 shrink-0 text-muted" />
      <input
        ref={inputRef}
        type="text"
        data-diff-find
        aria-label="Search diff lines"
        placeholder="Find in diff…"
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            onStep(event.shiftKey ? -1 : 1);
          } else if (event.key === "Escape") {
            event.preventDefault();
            onClose();
          }
        }}
        className="min-w-0 flex-1 rounded border border-border bg-background px-2 py-1 text-xs text-foreground outline-none focus:border-foreground/40"
      />
      <span className="shrink-0 tabular-nums text-secondary" aria-live="polite">
        {counter}
      </span>
      {current && (
        <span className="max-w-44 truncate text-muted max-md:hidden" title={current.filePath}>
          {current.filePath}
          {current.lineNumber !== null ? `:${current.lineNumber}` : ""}
        </span>
      )}
      <Button
        variant="ghost"
        size="sm"
        aria-label="Previous match"
        title={titledKey("Previous match", "shift+enter")}
        disabled={matches.length === 0}
        onClick={() => onStep(-1)}
      >
        <Icon name="chevron-up" className="size-3.5" />
      </Button>
      <Button
        variant="ghost"
        size="sm"
        aria-label="Next match"
        title={titledKey("Next match", "enter")}
        disabled={matches.length === 0}
        onClick={() => onStep(1)}
      >
        <Icon name="chevron-down" className="size-3.5" />
      </Button>
      <Button
        variant="ghost"
        size="sm"
        aria-label={t("Close find")}
        title={titledKey(t("Close find"), "escape")}
        onClick={onClose}
      >
        <Icon name="close" className="size-3.5" />
      </Button>
    </div>
  );
}
