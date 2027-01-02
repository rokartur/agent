// What a list of pull requests or issues shows instead of rows: their shapes while they are read, why there are none,
// and that some could not be read. After T3 Code's PullRequestGhosts.tsx, PullRequestListEmptyState.tsx and
// ui/empty.tsx at 146d4b69. Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import type { ReactNode } from "react";
import type { IconName } from "../icons";
import type { ForgeKind } from "./forge-ipc";
import { kindIcon } from "./forge-row";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { fadesToContent } from "./motion";

const TITLES = ["w-3/5", "w-2/5", "w-1/2", "w-2/3", "w-2/5", "w-3/5", "w-1/2"];
const METAS = ["w-2/5", "w-1/3", "w-2/5", "w-1/4", "w-1/3", "w-2/5", "w-1/3"];
const Bar = ({ className }: { className: string }) => (
  <span className={cn("block h-3 rounded bg-foreground/8", className)} />
);

export function ListGhost({ label }: { label: string }) {
  return (
    <div ref={fadesToContent} role="status" aria-label={label} className="flex flex-col gap-0.5">
      <p className="px-3 pb-1 text-xs font-medium text-muted">{label}</p>
      <div aria-hidden className="flex animate-skeleton flex-col gap-0.5">
        {TITLES.map((title, at) => (
          <div key={at} className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-2 rounded-md px-3 py-2.5">
            <Bar className="size-4 rounded-full" />
            <div className="flex min-w-0 flex-col gap-1.5">
              <Bar className={cn("h-4", title)} />
              <Bar className={cn("h-3.5", METAS[at]!)} />
            </div>
            <div className="flex flex-col items-end gap-1.5">
              <Bar className="w-12" />
              <Bar className="w-16" />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

export function ListEmpty({
  kind,
  title,
  children,
  actions,
}: {
  kind: ForgeKind;
  title: string;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-col items-center justify-center gap-6 p-6 text-center text-balance md:p-12">
      {kind === "pull_requests" ? <BranchMark /> : <Cards icon={kindIcon(kind)} />}
      <div className="flex max-w-sm flex-col items-center">
        <h2 className="text-xl font-semibold wrap-anywhere">{title}</h2>
        {children && <p className="mt-1 max-w-full text-sm text-balance wrap-break-word text-muted">{children}</p>}
      </div>
      {actions && <div className="flex flex-wrap justify-center gap-2">{actions}</div>}
    </div>
  );
}

export function EmptyAction({
  icon,
  spins,
  children,
  ...props
}: { icon: IconName; spins?: boolean; children: string } & Pick<
  Parameters<typeof Button>[0],
  "onClick" | "disabled" | "variant"
>) {
  return (
    <Button variant="secondary" size="sm" {...props}>
      <Icon name={icon} className={cn("size-3.5", spins && "animate-spin motion-reduce:animate-none")} />
      {children}
    </Button>
  );
}

/** The bar over rows that are there although a read of others failed. */
export function PartialFailure({ text, retry }: { text: string; retry: () => void }) {
  const t = useTranslation();
  return (
    <div
      role="alert"
      className="flex items-center justify-between gap-3 rounded-control border border-warning/30 bg-warning/5 px-3 py-2 text-xs"
    >
      <span className="min-w-0 wrap-anywhere whitespace-pre-wrap">{text}</span>
      <Button variant="secondary" size="sm" className="h-6 min-h-6 flex-none px-1.75 text-xs" onClick={retry}>
        {t("Retry")}
      </Button>
    </div>
  );
}

function BranchMark() {
  return (
    <svg
      aria-hidden
      viewBox="0 0 120 72"
      className="h-20 w-32 text-muted/60"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M10 58h100" className="text-muted/30" stroke="currentColor" />
      <circle cx="10" cy="58" r="5" fill="currentColor" fillOpacity={0.25} />
      <circle cx="110" cy="58" r="5" fill="currentColor" fillOpacity={0.25} />
      <path d="M30 58c0-18 8-26 24-26h4" />
      <path d="M90 58c0-18-8-26-24-26h-4" strokeDasharray="2 7" className="text-muted/50" stroke="currentColor" />
      <circle cx="60" cy="32" r="4" className="text-muted/45" stroke="currentColor" />
    </svg>
  );
}

const CARD = "flex size-9 items-center justify-center rounded-md border border-border bg-surface-raised";
export function Cards({ icon }: { icon: IconName }) {
  return (
    <div aria-hidden className="relative mb-6">
      <span className={cn(CARD, "absolute bottom-px origin-bottom-left -translate-x-0.5 scale-84 -rotate-10")} />
      <span className={cn(CARD, "absolute bottom-px origin-bottom-right translate-x-0.5 scale-84 rotate-10")} />
      <span className={cn(CARD, "relative shadow-resting")}>
        <Icon name={icon} className="size-4.5" />
      </span>
    </div>
  );
}
