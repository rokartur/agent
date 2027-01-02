import { cn } from "cn";
import { useRef, type ReactNode, type RefObject } from "react";
import type { IconName } from "../icons";
import { useComing } from "./coming";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { Tip } from "./tooltip";
import "./transcript.css";

/** Which match is shown, from 1, or 0 for none, and how many there are. */
export type FindMatches = { active: number; total: number };

/** A find field over a view: Enter steps to the next match, shift+Enter back, Escape closes. `matches` is null until
 * the view has looked. */
export function FindBar({
  label,
  inputRef,
  query,
  matches,
  className,
  before,
  options,
  children,
  onQuery,
  onStep,
  onClose,
}: {
  label: string;
  inputRef: RefObject<HTMLInputElement | null>;
  query: string;
  matches: FindMatches | null;
  className?: string;
  /** Stands before the field, `options` after it and `children` under the row. */
  before?: ReactNode;
  options?: ReactNode;
  children?: ReactNode;
  onQuery: (query: string) => void;
  onStep: (by: number) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const found = query.trim() ? matches : null;
  const bar = useRef<HTMLDivElement>(null);
  useComing(bar, { from: { y: -6 }, to: { y: -3 } });
  return (
    <div
      ref={bar}
      role="search"
      className={cn(
        "find-bar transcript-glass absolute top-2 right-2 z-40 w-[min(22rem,calc(100%-1.5rem))] rounded-surface border border-foreground/10 pe-1 has-[input:focus-visible]:border-foreground/18",
        className,
      )}
      // WebKit focuses no clicked button, and the field would lose the keyboard and with it Enter and Escape.
      onMouseDown={(event) => !(event.target instanceof HTMLInputElement) && event.preventDefault()}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Escape") onClose();
        else if (event.key === "Enter" && event.target === inputRef.current) onStep(event.shiftKey ? -1 : 1);
        else return;
        event.preventDefault();
      }}
    >
      <div className={cn("flex flex-wrap items-center gap-x-0.5", before && "ps-1.5")}>
        {before}
        <input
          ref={inputRef}
          aria-label={label}
          placeholder={label}
          spellCheck={false}
          autoComplete="off"
          value={query}
          onChange={(event) => onQuery(event.target.value)}
          className={cn(
            "h-8.5 flex-1 bg-transparent pe-2 text-sm outline-none placeholder:text-muted",
            options ? "min-w-24" : "min-w-0",
            before ? "ps-1" : "ps-[calc(var(--radius-surface)-1px)]",
          )}
        />
        {options}
        <div className="ms-auto flex h-8.5 items-center gap-0.5">
          <span
            aria-live="polite"
            className={cn(
              "min-w-10 px-1 text-center text-xs tabular-nums",
              found?.total === 0 ? "text-danger" : "text-muted",
            )}
          >
            {found && `${found.active}/${found.total}`}
          </span>
          <FindButton
            label={t("Previous match")}
            keys="shift-enter"
            icon="chevron-up"
            disabled={!found?.total}
            onClick={() => onStep(-1)}
          />
          <FindButton
            label={t("Next match")}
            keys="enter"
            icon="chevron-down"
            disabled={!found?.total}
            onClick={() => onStep(1)}
          />
          <FindButton label={t("Close find")} keys="escape" icon="close" onClick={onClose} />
        </div>
      </div>
      {children}
    </div>
  );
}

export function FindButton({
  label,
  keys,
  icon,
  disabled,
  expanded,
  onClick,
}: {
  label: string;
  keys?: string;
  icon: IconName;
  disabled?: boolean;
  expanded?: boolean;
  onClick: () => void;
}) {
  return (
    <Tip label={label} keys={keys}>
      <button
        type="button"
        aria-label={label}
        aria-expanded={expanded}
        disabled={disabled}
        onClick={onClick}
        className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground disabled:pointer-events-none disabled:opacity-50"
      >
        <Icon name={icon} className="size-3.5" />
      </button>
    </Tip>
  );
}
