import type { RefObject } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { titledKey } from "./key-title";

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
  const t = useTranslation();
  return (
    <div
      role="search"
      className="absolute top-2 right-4 flex items-center gap-1 rounded-lg border border-border bg-surface p-1 shadow-md"
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Escape") onClose();
        else if (event.key === "Enter") onStep(event.shiftKey ? -1 : 1);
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
      <FindButton label="Previous match" keys="shift+enter" icon="chevron-up" onClick={() => onStep(-1)} />
      <FindButton label="Next match" keys="enter" icon="chevron-down" onClick={() => onStep(1)} />
      <FindButton label={t("Close find")} keys="escape" icon="close" onClick={onClose} />
    </div>
  );
}

function FindButton({
  label,
  keys,
  icon,
  onClick,
}: {
  label: string;
  keys: string;
  icon: IconName;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={titledKey(label, keys)}
      onClick={onClick}
      className="rounded-md p-1.5 text-secondary hover:bg-surface-muted hover:text-foreground"
    >
      <Icon name={icon} />
    </button>
  );
}
