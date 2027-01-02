// A computer in Settings → Environments, and the menu at the end of such a row. Adapted from T3 Code,
// apps/web/src/components/settings/EnvironmentRow.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { cn } from "cn";
import { Fragment, type ReactNode } from "react";
import { EnvironmentIcon, type EnvironmentIconName } from "./environment-icons";
import type { Tone } from "./environment-model";
import { Fold } from "./fold";
import { Icon } from "./icon";

const DOTS: Record<Tone, string> = {
  success: "bg-success",
  info: "bg-info",
  warning: "bg-warning",
  danger: "bg-danger",
  neutral: "bg-muted/40",
};

export function StatusDot({ tone }: { tone: Tone }) {
  return <span aria-hidden className={cn("size-1.5 shrink-0 rounded-full transition-colors", DOTS[tone])} />;
}

export function EnvironmentRow({
  icon,
  fallback,
  label,
  tone,
  subtitle,
  detail,
  children,
}: {
  icon: string;
  fallback: EnvironmentIconName;
  label: string;
  tone?: Tone;
  subtitle?: ReactNode;
  /** What stands under the row, over its full width. */
  detail?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 px-3 py-2.5 sm:px-4"
    >
      <EnvironmentIcon name={icon} fallback={fallback} className="size-4 text-muted" />
      <div className="min-w-0">
        <p className="flex items-center gap-1.5 text-sm font-medium">
          <span className="truncate">{label}</span>
          {tone && <StatusDot tone={tone} />}
        </p>
        {subtitle && <div className="truncate text-xs text-muted">{subtitle}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-1">{children}</div>
      <Fold open={!!detail} className="col-span-2 col-start-2 min-w-0">
        {detail}
      </Fold>
    </div>
  );
}

export type RowAction = { label: string; run: () => void; disabled?: boolean; danger?: boolean };

export function RowMenu({
  label,
  actions,
}: {
  label: string;
  actions: readonly (RowAction | false | undefined | "")[];
}) {
  return (
    <Menu>
      <MenuTrigger
        aria-label={label}
        className="grid size-7 place-items-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground"
      >
        <Icon name="ellipsis" className="size-4" />
      </MenuTrigger>
      <MenuContent align="end">
        {actions.map(
          (action, index) =>
            action && (
              <Fragment key={action.label}>
                {action.danger && index > 0 && <MenuSeparator />}
                <MenuItem
                  variant={action.danger ? "danger" : undefined}
                  disabled={action.disabled}
                  onSelect={action.run}
                >
                  {action.label}
                </MenuItem>
              </Fragment>
            ),
        )}
      </MenuContent>
    </Menu>
  );
}

/** The "Details" button of a row's subtitle. */
export function DetailsButton({
  open,
  label,
  name,
  onToggle,
}: {
  open: boolean;
  label: string;
  /** What assistive tech reads: the row's name goes with it. */
  name: string;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      aria-expanded={open}
      aria-label={name}
      className="inline-flex items-center gap-0.5 rounded-sm hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent"
      onClick={onToggle}
    >
      {label}
      <Icon
        name="chevron-right"
        className={cn("size-3 transition-[rotate] duration-(--duration-spring) ease-spring", open && "rotate-90")}
      />
    </button>
  );
}
