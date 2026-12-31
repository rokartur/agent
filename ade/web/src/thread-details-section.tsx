// The parts every section of the thread details card is made of: its heading, rows, round actions and "Show more".
// Markup, sizes and behavior are ported from T3 Code (ThreadDetailsSection.tsx, ThreadDetailsControl.tsx and
// threadDetailsPanelStyles.ts at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import type { ComponentProps, ReactElement, ReactNode } from "react";
import { surface } from "virtual:icons";
import type { SurfaceIcon } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

const HOVER = "hover:bg-black/[0.035] dark:hover:bg-white/[0.08]";
const FOCUS = "focus-visible:[--focus-outline-offset:-2px]";
export const ROW = cn(
  "flex h-8 w-full min-w-0 items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] font-medium text-foreground/80 transition-[scale] active:scale-[0.97] motion-reduce:transition-none",
  HOVER,
  FOCUS,
);
/** The first line of a row that has a second one under it. */
export const TITLE_ROW = cn(ROW, "h-auto min-h-8 items-start pt-1.5 pb-0");
export const META_LINE = "flex h-5 min-w-0 items-center ps-9 pe-2.5 text-xs text-muted";
export const PILL = cn(
  "flex h-5 shrink-0 items-center gap-1 rounded-md bg-black/[0.035] px-1.5 text-xs font-medium text-foreground/80 hover:text-foreground disabled:opacity-60 dark:bg-white/[0.08]",
  FOCUS,
);
export const PILL_DANGER = cn(PILL, "bg-danger/10 text-danger hover:bg-danger/15 hover:text-danger dark:bg-danger/10");
const SMALL = "text-[0.6875rem]";
export const SMALL_TEXT = cn(SMALL, "text-muted");

/** One of the glyphs Lucide draws for what the app's own set lacks. */
export function Glyph({ name, className, label }: { name: SurfaceIcon; className?: string; label?: string }) {
  return (
    <span
      {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}
      className={cn("inline-block size-4 shrink-0 bg-current", className)}
      style={{ maskImage: `url("${surface[name]}")`, maskSize: "100% 100%" }}
    />
  );
}

/** A block of the card with a heading and its actions. */
export function TitledSection({
  title,
  label = title,
  actions,
  showHeading = true,
  children,
  ...props
}: Omit<ComponentProps<"section">, "title" | "className"> & {
  title: string;
  /** The region's name when the heading says more, as a count does. */
  label?: string;
  actions?: ReactNode;
  showHeading?: boolean;
}) {
  return (
    <section {...props} aria-label={label} className="thread-details-section">
      {showHeading && (
        <div className="mb-1 flex min-h-8 min-w-0 items-center justify-between gap-2 px-2.5">
          <h3 className={cn("min-w-0 truncate font-medium select-none", SMALL_TEXT)}>{title}</h3>
          {actions && <div className="flex shrink-0 items-center gap-0.5">{actions}</div>}
        </div>
      )}
      {children}
    </section>
  );
}

/** Shows `label` beside a control on hover and focus. */
export function Tip({ label, children }: { label: ReactNode; children: ReactElement }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      <TooltipContent
        side="left"
        className="max-w-80 border-border bg-[var(--surface-raised)] px-2 py-1 text-foreground"
      >
        {label}
      </TooltipContent>
    </TooltipRoot>
  );
}

export function IconAction({
  label,
  danger = false,
  className,
  children,
  ...props
}: Omit<ComponentProps<"button">, "aria-label"> & { label: string; danger?: boolean }) {
  return (
    <Tip label={label}>
      <button
        type="button"
        {...props}
        aria-label={label}
        className={cn(
          "flex size-6 shrink-0 items-center justify-center rounded-md disabled:opacity-50",
          HOVER,
          FOCUS,
          danger ? "text-danger" : "text-foreground/80",
          className,
        )}
      >
        {children}
      </button>
    </Tip>
  );
}

/** The filled square that stops something. It shows while its row, a `group`, is pointed at or holds the focus. */
export function StopAction({ label, ...props }: { label: string; disabled?: boolean; onClick: () => void }) {
  return (
    <span className="absolute top-1/2 right-1 -translate-y-1/2 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
      <IconAction label={label} danger {...props}>
        <span aria-hidden className="size-2.5 rounded-[2px] bg-current" />
      </IconAction>
    </span>
  );
}

/** "Show 4 more" and "Show less". */
export function MoreRow({ hidden, onClick }: { hidden: number; onClick: () => void }) {
  const t = useTranslation();
  return (
    <button
      type="button"
      aria-expanded={hidden === 0}
      className={cn(ROW, "text-muted active:scale-100")}
      onClick={onClick}
    >
      <Icon name={hidden ? "chevron-down" : "chevron-up"} />
      {hidden ? t("Show {count} more", { count: hidden }) : t("Show less")}
    </button>
  );
}
