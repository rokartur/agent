// The small parts the panel of one pull request is made of.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import { useState, type ComponentProps, type ReactElement, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { relativeTime } from "./diagnostics-model";
import type { ForgeAction, ForgeItem, ForgeOutcome } from "./forge-ipc";
import type { Outcome } from "./forge-panel-model";
import { Icon } from "./icon";
import type { Translate } from "./internationalization";
import { useTranslation } from "./internationalization";
import "./forge-panel.css";

/** Does `action`; `taken` runs once the host took it, in whole or in part, never when it failed or was not confirmed. */
export type Act = (action: ForgeAction, taken?: (outcome: ForgeOutcome) => void) => Promise<void>;
/** What every part of the panel is told: the item as it shows, and how to change it. */
export type Shown = { session: string; number: number; shown: ForgeItem; busy: boolean; act: Act };

export const ago = (at: number, t: Translate) => relativeTime(Date.now() - at, t).label;

export function copy(text: string, t: Translate) {
  void navigator.clipboard.writeText(text);
  notify({ type: "success", title: t("Copied"), description: text });
}

export function Hint({ text, children }: { text: ReactNode; children: ReactElement }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      <TooltipContent side="bottom">{text}</TooltipContent>
    </TooltipRoot>
  );
}

/** The first letter of a login in a circle: the host gives no picture of its people. */
export function Face({ login, size, className, ...props }: { login: string; size: number } & ComponentProps<"span">) {
  return (
    <span
      aria-hidden
      {...props}
      className={cn(
        "flex flex-none items-center justify-center rounded-full bg-surface-muted font-medium text-secondary uppercase",
        className,
      )}
      style={{ width: size, height: size, fontSize: size * 0.55, lineHeight: `${size}px` }}
    >
      {login.slice(0, 1)}
    </span>
  );
}

/** A 24 px button of a glyph alone. */
export function GlyphButton({
  icon,
  label,
  size = 14,
  className,
  ...props
}: Omit<ComponentProps<typeof Button>, "children" | "variant" | "size"> & {
  icon: IconName;
  label: string;
  size?: 14 | 16;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      title={label}
      aria-label={label}
      {...props}
      className={cn("size-6 min-h-6! flex-none px-0", className)}
    >
      <Icon name={icon} className={size === 14 ? "size-3.5" : "size-4"} />
    </Button>
  );
}

/** A quiet button of 12 px words beside a heading. */
export function SmallButton({
  icon,
  children,
  className,
  ...props
}: ComponentProps<typeof Button> & { icon: IconName }) {
  return (
    <Button variant="ghost" size="sm" {...props} className={cn("h-6 min-h-6 gap-1 px-1.5 text-xs", className)}>
      <Icon name={icon} className="size-3.5" />
      {children}
    </Button>
  );
}

const OUTCOMES: Record<Outcome, [IconName, string]> = {
  Passed: ["circle-check", "text-success"],
  Skipped: ["circle-check", "text-muted"],
  Failed: ["circle-x", "text-danger"],
  Running: ["loader-circle", "animate-spin text-warning motion-reduce:animate-none"],
};
export function OutcomeIcon({ outcome }: { outcome: Outcome }) {
  const [icon, className] = OUTCOMES[outcome];
  return <Icon name={icon} className={cn("size-3.5 flex-none", className)} />;
}

/** A field of one line with its button, whose text becomes an action; it empties once the host took it. */
export function LineField({
  label,
  initial = "",
  action,
  busy,
  send,
}: {
  label: string;
  initial?: string;
  action: string;
  busy: boolean;
  send: (text: string, taken: () => void) => void | Promise<void>;
}) {
  const [text, setText] = useState(initial);
  const [kept, keep] = useState(initial);
  if (kept !== initial) {
    keep(initial);
    setText(initial);
  }
  return (
    <form
      className="flex min-w-0 flex-1 items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (busy || !text.trim()) return;
        const sent = text;
        void send(text.trim(), () => {
          if (!initial) setText((now) => (now === sent ? "" : now));
        });
      }}
    >
      <div className="min-w-30 flex-1">
        <Input
          label={label}
          hideLabel
          placeholder={label}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
      </div>
      <Button type="submit" variant="secondary" size="sm" disabled={busy || !text.trim()}>
        {action}
      </Button>
    </form>
  );
}

/** A part of the summary under a heading that folds it and stays in view while its content scrolls. */
export function Section({
  title,
  open,
  onOpenChange,
  end,
  children,
}: {
  title: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  end?: ReactNode;
  children: ReactNode;
}) {
  const [shown, show] = useState(open);
  if (open && !shown) show(true);
  return (
    <section aria-label={title} className="forge-section">
      <header>
        <button
          type="button"
          aria-expanded={open}
          className="flex items-center gap-1 rounded-sm hover:text-foreground"
          onClick={() => onOpenChange(!open)}
        >
          {title}
          <Icon name="chevron-right" className={cn("size-3.5 transition-transform", open && "rotate-90")} />
        </button>
        {end}
      </header>
      <div className="forge-fold" inert={!open} data-folded={!open || undefined}>
        <div>{shown && <div className="px-4 pb-4">{children}</div>}</div>
      </div>
    </section>
  );
}

/** Names in frames, each with its × where the host lets them go. */
export function Removable({
  label,
  none,
  names,
  busy,
  remove,
}: {
  label: string;
  none: string;
  names: string[];
  busy: boolean;
  remove?: (name: string) => void | Promise<void>;
}) {
  const t = useTranslation();
  return (
    <p className="flex flex-wrap items-center gap-1 text-xs text-secondary">
      {`${t(label)}: ${names.length === 0 ? t(none) : ""}`}
      {names.map((name) => (
        <span key={name} className="flex items-center gap-1 rounded-md border border-border px-1">
          {name}
          {remove && (
            <button
              type="button"
              aria-label={t("Remove {name}", { name })}
              disabled={busy}
              onClick={() => void remove(name)}
            >
              ×
            </button>
          )}
        </span>
      ))}
    </p>
  );
}
