import { cn } from "cn";
import { useEffect, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { DrawnCheck } from "./icon-swap";
import { Tip } from "./tooltip";
import "./transcript.css";

export const messageButton =
  "flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted hover:bg-surface-muted hover:text-foreground focus-visible:text-foreground disabled:pointer-events-none disabled:opacity-50";

/** T3 Code's icon-xs ghost button: 24px with a 12px icon, named by its tooltip. */
export function MessageButton({
  label,
  icon,
  iconClass,
  pressed,
  disabled,
  onClick,
  children,
}: {
  label: string;
  icon: IconName;
  iconClass?: string;
  pressed?: boolean;
  disabled?: boolean;
  onClick: () => void;
  /** Shown for the icon. */
  children?: ReactNode;
}) {
  return (
    <Tip label={label}>
      <button
        type="button"
        aria-label={label}
        aria-pressed={pressed}
        disabled={disabled}
        onClick={onClick}
        className={cn(messageButton, pressed && "bg-surface-muted text-foreground")}
      >
        {children || <Icon name={icon} className={cn("size-3", iconClass)} />}
      </button>
    </Tip>
  );
}

/** Copies `text`, and says so for a moment. */
export function CopyButton({
  label,
  copiedLabel = label,
  text,
  icon = "copy",
  shownFor = 1600,
}: {
  label: string;
  copiedLabel?: string;
  text: string | (() => string);
  icon?: IconName;
  shownFor?: number;
}) {
  const [state, setState] = useState<"idle" | "copied" | "back">("idle");
  const copied = state === "copied";
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setState("back"), shownFor);
    return () => clearTimeout(timer);
  }, [copied, shownFor]);
  // By CSS and not an IconSwap: every row of the thread has this button, and few are pressed.
  return (
    <MessageButton
      label={copied ? copiedLabel : label}
      icon={icon}
      iconClass={state === "back" ? "message-glyph-back" : undefined}
      onClick={() =>
        void navigator.clipboard.writeText(typeof text === "string" ? text : text()).then(() => setState("copied"))
      }
    >
      {copied && (
        <span data-glyph="" className="relative grid">
          <Icon name={icon} className="message-glyph-gone absolute size-3" />
          <DrawnCheck />
        </span>
      )}
    </MessageButton>
  );
}
