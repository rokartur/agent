import { Button } from "@rokartur/ui/button";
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
      aria-label={label}
      data-focus-frame=""
      className="panel absolute top-2 right-3 flex w-[min(24rem,calc(100%-1.5rem))] items-center gap-1 transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:-translate-y-2 starting:opacity-0"
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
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
        className="h-control-xs min-w-0 flex-1 bg-transparent px-2 text-sm placeholder:text-muted"
      />
      <span aria-live="polite" className="max-w-24 truncate text-xs text-secondary tabular-nums">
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
    <Button
      type="button"
      variant="ghost"
      size="icon-xs"
      aria-label={label}
      title={titledKey(label, keys)}
      onClick={onClick}
    >
      <Icon name={icon} />
    </Button>
  );
}
