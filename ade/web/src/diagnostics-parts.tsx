// The pieces the diagnostics sections are drawn with: a number under its label, a table that scrolls sideways, the
// time since a read, the refresh and signal buttons. Adapted from T3 Code,
// apps/web/src/components/settings/DiagnosticsSettings.tsx, ProcessSignalActions.tsx and ExpandableText.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import "./diagnostics.css";
import { ScrollArea } from "@rokartur/ui/scroll-area";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactElement,
  type ReactNode,
} from "react";
import { DiagnosticsIcon, type DiagnosticsIconName } from "./diagnostics-icons";
import type { ProcessSignal } from "./diagnostics-ipc";
import {
  aroundValue,
  diagnosticsFormat,
  msUntilRelativeChange,
  relativeElapsedMs,
  relativeTime,
  shortenTraceId,
  type DiagnosticsFormat,
  type RelativeTime,
  type Tone,
} from "./diagnostics-model";
import { useLocale, useTranslation } from "./internationalization";

/** The page's numbers in the language the app shows. */
export function useDiagnosticsFormat(): DiagnosticsFormat {
  const { formattingLocale, translate } = useLocale();
  return useMemo(() => diagnosticsFormat(formattingLocale, translate), [formattingLocale, translate]);
}

/** The time since `at` as its label reads now, drawn again when the label changes. */
export function useRelativeTime(at: number | null): RelativeTime | null {
  const t = useTranslation();
  const subscribe = useCallback(
    (onChange: () => void) => {
      if (at === null) return () => {};
      let timer: ReturnType<typeof setTimeout> | undefined;
      const schedule = () => {
        timer = setTimeout(
          () => {
            onChange();
            schedule();
          },
          msUntilRelativeChange(at, Date.now()),
        );
      };
      schedule();
      return () => clearTimeout(timer);
    },
    [at],
  );
  const elapsed = () => (at === null ? null : relativeElapsedMs(at, Date.now()));
  const elapsedMs = useSyncExternalStore(subscribe, elapsed, elapsed);
  return elapsedMs === null ? null : relativeTime(elapsedMs, t);
}

export function Tip({ label, code, children }: { label: ReactNode; code?: boolean; children: ReactElement }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>{children}</TooltipTrigger>
      <TooltipContent
        side="bottom"
        className={code ? "max-w-[min(40rem,90vw)] break-all font-mono text-xs" : undefined}
      >
        {label}
      </TooltipContent>
    </TooltipRoot>
  );
}

/** A 20px button that is only an icon, named for assistive tech and in its tooltip. */
export function MicroButton({
  icon,
  label,
  tip = label,
  size = "micro",
  spinning,
  className,
  ...props
}: Omit<ComponentProps<"button">, "children" | "aria-label"> & {
  icon: DiagnosticsIconName;
  label: string;
  tip?: ReactNode;
  size?: "micro" | "xs";
  spinning?: boolean;
}) {
  return (
    <Tip label={tip}>
      <button
        type="button"
        aria-label={label}
        className={cn(
          "inline-flex shrink-0 cursor-pointer items-center justify-center text-muted hover:bg-surface-muted hover:text-foreground disabled:pointer-events-none disabled:opacity-50",
          size === "micro" ? "size-5 rounded-sm" : "size-6 rounded-md",
          className,
        )}
        {...props}
      >
        <DiagnosticsIcon
          name={icon}
          className={cn("size-3.5", size === "micro" && "size-3", spinning && "diagnostics-spin")}
        />
      </button>
    </Tip>
  );
}

/** A button that reads as a word in a line of text: 11px in a table, or the size of the line it stands in. */
export function InlineButton({
  tone = "muted",
  size = "2xs",
  className,
  ...props
}: ComponentProps<"button"> & { tone?: "muted" | "destructive"; size?: "2xs" | "inherit" }) {
  return (
    <button
      type="button"
      className={cn(
        "inline-flex cursor-pointer items-center rounded-sm px-1 font-medium underline-offset-2 hover:underline disabled:pointer-events-none disabled:opacity-50",
        size === "2xs" && "diagnostics-2xs",
        tone === "destructive" ? "text-danger/80 hover:text-danger" : "text-muted hover:text-foreground",
        className,
      )}
      {...props}
    />
  );
}

export function RefreshButton({
  pending,
  label,
  tip,
  size = "xs",
  onClick,
}: {
  pending: boolean;
  label: string;
  tip?: ReactNode;
  size?: "micro" | "xs";
  onClick: () => void;
}) {
  return (
    <MicroButton
      icon="refresh-cw"
      size={size}
      label={label}
      tip={tip}
      spinning={pending}
      disabled={pending}
      onClick={onClick}
    />
  );
}

/** "Checked 5m ago": when the numbers under it were read. */
export function LastChecked({ at }: { at: number | null }) {
  const t = useTranslation();
  const relative = useRelativeTime(at);
  if (relative === null) return <span className="diagnostics-2xs text-muted/50">{t("Checking")}</span>;
  return <Elapsed relative={relative} withSuffix="Checked {time} ago" bare="Checked {time}" />;
}

/** "Updated 5m ago": when the monitor last sampled. */
export function LastSample({ at }: { at: number | null }) {
  const t = useTranslation();
  const relative = useRelativeTime(at);
  if (relative === null) return <span className="diagnostics-2xs text-muted/55">{t("Waiting for sample")}</span>;
  return <Elapsed relative={relative} withSuffix="Updated {time} ago" bare="Updated {time}" />;
}

function Elapsed({ relative, withSuffix, bare }: { relative: RelativeTime; withSuffix: string; bare: string }) {
  const t = useTranslation();
  const [before, after] = aroundValue(t, relative.suffix ? withSuffix : bare, "time");
  return (
    <span className="diagnostics-2xs text-muted/60">
      {before}
      <span className="font-mono tabular-nums">{relative.value}</span>
      {after}
    </span>
  );
}

/** The time since a moment, kept on one line of a table. */
export function RelativeTimeNoWrap({ at }: { at: number }) {
  const relative = useRelativeTime(at);
  return relative === null ? null : relative.label.replaceAll(" ", "\u00a0");
}

export function StatBlock({
  label,
  value,
  tooltip,
  tone = "default",
}: {
  label: string;
  value: string;
  tooltip?: ReactNode;
  tone?: Tone;
}) {
  const t = useTranslation();
  return (
    <div className="min-w-0 border-border/60 px-4 py-3 sm:px-5">
      <div className="diagnostics-2xs flex min-w-0 items-center gap-1.5 font-medium uppercase tracking-widest text-muted/70">
        <span className="min-w-0 truncate">{label}</span>
        {tooltip ? (
          <Tip label={tooltip}>
            <button
              type="button"
              className="inline-flex size-3.5 shrink-0 cursor-pointer items-center justify-center rounded-sm text-muted/60 hover:text-foreground"
              aria-label={t("{label} details", { label })}
            >
              <DiagnosticsIcon name="info" className="size-3" />
            </button>
          </Tip>
        ) : null}
      </div>
      <div
        className={cn(
          "mt-1 truncate font-mono text-lg font-semibold tabular-nums text-foreground",
          tone === "warning" && "text-warning",
          tone === "danger" && "text-danger",
        )}
      >
        {value}
      </div>
    </div>
  );
}

export function StatsGrid({ children }: { children: ReactNode }) {
  return (
    <div className="relative grid grid-cols-2 sm:grid-cols-4">
      <span className="pointer-events-none absolute inset-y-0 left-1/2 w-px bg-border/60" aria-hidden />
      <span className="pointer-events-none absolute inset-x-0 top-1/2 h-px bg-border/60 sm:hidden" aria-hidden />
      <span className="pointer-events-none absolute inset-y-0 left-1/4 hidden w-px bg-border/60 sm:block" aria-hidden />
      <span className="pointer-events-none absolute inset-y-0 left-3/4 hidden w-px bg-border/60 sm:block" aria-hidden />
      {children}
    </div>
  );
}

export function EmptyRows({ label }: { label: string }) {
  return <div className="px-4 py-4 text-xs text-muted sm:px-5">{label}</div>;
}

/** What went wrong with a read, under the numbers it would have filled. */
export function Problems({ children }: { children: ReactNode }) {
  return <div className="space-y-2 border-t border-border/60 px-4 py-3 text-xs text-muted sm:px-5">{children}</div>;
}

export function Problem({ tone = "danger", children }: { tone?: "danger" | "warning"; children: ReactNode }) {
  return (
    <div role="alert" className={cn("flex items-start gap-2", tone === "warning" ? "text-warning" : "text-danger")}>
      <DiagnosticsIcon name="triangle-alert" className="mt-px size-3.5" />
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </div>
  );
}

export function DiagnosticsTable({
  label,
  headers,
  children,
  minTableWidth = "min-w-[640px]",
  columnWidths,
}: {
  label: string;
  headers: readonly string[];
  children: ReactNode;
  minTableWidth?: string;
  columnWidths?: readonly string[];
}) {
  return (
    <ScrollArea orientation="horizontal" label={label} className="w-full max-w-full">
      <table className={cn("w-full text-left text-xs", minTableWidth, columnWidths && "table-fixed")}>
        {columnWidths ? (
          <colgroup>
            {headers.map((header, index) => (
              <col key={header} className={columnWidths[index]} />
            ))}
          </colgroup>
        ) : null}
        <thead className="diagnostics-2xs border-b border-border/60 uppercase tracking-widest text-muted/70">
          <tr>
            {headers.map((header, index) => (
              <th
                key={header}
                scope="col"
                className={cn(
                  "whitespace-nowrap px-4 py-2.5 font-semibold first:sm:pl-5 last:sm:pr-5",
                  !columnWidths && index === headers.length - 1 && "w-px",
                )}
              >
                {header.replaceAll(" ", "\u00a0")}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-border/60">{children}</tbody>
      </table>
    </ScrollArea>
  );
}

/** Copies `text` and says for a moment that it did, or that the system refused the clipboard. */
export function useCopy(resetMs = 1_200): { copied: boolean; failed: boolean; copy: (text: string) => void } {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = useCallback(
    (text: string) => {
      const settle = (next: "copied" | "failed") => {
        setState(next);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setState("idle"), resetMs);
      };
      void navigator.clipboard.writeText(text).then(
        () => settle("copied"),
        () => settle("failed"),
      );
    },
    [resetMs],
  );
  return { copied: state === "copied", failed: state === "failed", copy };
}

export function TraceIdCell({ traceId }: { traceId: string }) {
  const t = useTranslation();
  const { copied, failed, copy } = useCopy();
  return (
    <div className="flex w-full min-w-0 max-w-full items-center gap-2">
      <Tip label={traceId} code>
        <span className="diagnostics-2xs min-w-0 flex-1 truncate font-mono">{shortenTraceId(traceId)}</span>
      </Tip>
      <MicroButton
        icon={copied ? "check" : "copy"}
        label={copied ? t("Copied trace ID") : t("Copy trace ID")}
        tip={copied ? t("Copied") : failed ? t("Failed to copy trace ID to the clipboard.") : t("Copy full trace ID")}
        onClick={() => copy(traceId)}
      />
    </div>
  );
}

/** A long text shown by its first lines, with a button for the rest. */
export function ExpandableText({
  text,
  collapsedClassName = "line-clamp-3",
  expandLabel,
}: {
  text: string;
  collapsedClassName?: string;
  expandLabel?: string;
}) {
  const t = useTranslation();
  const textId = useId();
  const [expanded, setExpanded] = useState(false);
  const canExpand = text.length > 180 || text.includes("\n");
  return (
    <div className="min-w-0">
      <div id={textId} className={cn("whitespace-pre-wrap break-words", !expanded && canExpand && collapsedClassName)}>
        {text}
      </div>
      {canExpand ? (
        <InlineButton
          aria-expanded={expanded}
          aria-controls={textId}
          className="-ml-1 mt-1"
          onClick={() => setExpanded((value) => !value)}
        >
          {expanded ? t("Show less") : (expandLabel ?? t("Show full error"))}
        </InlineButton>
      ) : null}
    </div>
  );
}

const SIGNAL_SHORT_NAMES = { SIGINT: "INT", SIGKILL: "KILL" } as const;

/** The two signals a process the app started can be sent. */
export function ProcessSignalActions({
  disabled,
  onSignal,
}: {
  disabled: boolean;
  onSignal: (signal: ProcessSignal) => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex items-center justify-end gap-1.5">
      {(["SIGINT", "SIGKILL"] as const).map((signal) => (
        <Tip key={signal} label={t("Send {signal}", { signal })}>
          <InlineButton
            disabled={disabled}
            aria-label={t("Send {signal}", { signal })}
            tone={signal === "SIGKILL" ? "destructive" : "muted"}
            onClick={() => onSignal(signal)}
          >
            {SIGNAL_SHORT_NAMES[signal]}
          </InlineButton>
        </Tip>
      ))}
    </div>
  );
}
