// The parts every section of the thread details card is made of: its heading, rows, round actions and "Show more".
// Markup, sizes and behavior are ported from T3 Code (ThreadDetailsSection.tsx, ThreadDetailsControl.tsx and
// threadDetailsPanelStyles.ts at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import type { ComponentProps, ReactElement, ReactNode } from "react";
import { surface } from "virtual:icons";
import type { SurfaceIcon } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

const FOCUS = "focus-visible:[--focus-outline-offset:-2px]";
export const ROW = cn(
  "press flex h-8 w-full min-w-0 items-center gap-2.5 rounded-control px-2.5 text-left text-sm font-medium text-foreground/80 hover:bg-hover",
  FOCUS,
);
/** The name part of a `SplitRow`. */
export const SPLIT_PRIMARY = cn(ROW, "w-auto flex-1 rounded-e-none disabled:opacity-50");
/** The chevron part at the right end of a `SplitRow`. */
export const SPLIT_CHEVRON = cn(
  "flex min-h-8 w-8 shrink-0 items-center justify-center self-stretch rounded-s-none rounded-e-control border-0 bg-transparent p-0 text-muted",
  "hover:bg-hover",
  FOCUS,
);
/** The first line of a row that has a second one under it. */
export const TITLE_ROW = cn(ROW, "h-auto min-h-8 items-start pt-1.5 pb-0");
export const META_LINE = "flex h-5 min-w-0 items-center ps-9 pe-2.5 text-xs text-muted";
export const PILL = cn(
  "press flex h-5 shrink-0 items-center gap-1 rounded-sm bg-selected px-1.5 text-xs font-medium text-foreground/80 hover:text-foreground disabled:opacity-50",
  FOCUS,
);
export const PILL_DANGER = cn(PILL, "bg-danger/10 text-danger hover:bg-danger/15 hover:text-danger");
export const SMALL_TEXT = "text-2xs text-muted";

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

/** A row of two parts, `children` and its chevron. The hairline between them shows only while the pair is in use. */
export function SplitRow({
  label,
  end,
  compact = false,
  children,
}: {
  label?: string;
  end: ReactNode;
  compact?: boolean;
  children: ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className={cn(
        "group/details-split flex min-w-0 items-center rounded-control has-[[aria-expanded=true]]:bg-selected",
        compact ? "h-6 w-[50px] border border-border" : "w-full hover:bg-hover",
      )}
    >
      {children}
      <span
        aria-hidden
        className={cn(
          "w-px shrink-0",
          compact
            ? "h-full bg-border"
            : "h-4 bg-transparent group-hover/details-split:bg-border/65 group-has-[[aria-expanded=true]]/details-split:bg-border/65",
        )}
      />
      {end}
    </div>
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
      <TooltipContent side="left" className="max-w-80">
        {label}
      </TooltipContent>
    </TooltipRoot>
  );
}

export function IconAction({
  label,
  danger = false,
  className,
  ...props
}: Omit<ComponentProps<typeof Button>, "aria-label" | "variant"> & { label: string; danger?: boolean }) {
  return (
    <Tip label={label}>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        {...props}
        aria-label={label}
        className={cn("shrink-0", danger && "text-danger hover:text-danger", className)}
      />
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
    <button type="button" aria-expanded={hidden === 0} className={cn(ROW, "text-muted")} onClick={onClick}>
      <Icon name={hidden ? "chevron-down" : "chevron-up"} />
      {hidden ? t("Show {count} more", { count: hidden }) : t("Show less")}
    </button>
  );
}
