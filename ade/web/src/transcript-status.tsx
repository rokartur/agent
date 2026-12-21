// T3 Code's lines under the thread and its error banner (CHAT-62): ThreadStatusLine and ThreadNow sit over the
// composer in the chat column, ThreadErrorBanner over the thread with the composer column's width.
import { useEffect, useState } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";

const LINE = "mx-auto flex w-full max-w-[46rem] min-w-0 items-center gap-1.5 px-1 pb-2 text-xs text-secondary";

/** A status line over the composer: an icon, what is going on, a detail after a dot, and one inline action. */
export function TranscriptStatusLine({
  icon,
  label,
  detail,
  action,
}: {
  icon?: IconName;
  label: string;
  detail?: string;
  action?: { label: string; onClick: () => void };
}) {
  return (
    <div data-status-line="" className={LINE}>
      {icon && <Icon name={icon} className="size-3.5 shrink-0" />}
      <span className="min-w-0 truncate">{label}</span>
      {detail && (
        <>
          <span aria-hidden="true">·</span>
          <span className="min-w-0 truncate">{detail}</span>
        </>
      )}
      {action && (
        <button
          type="button"
          onClick={action.onClick}
          className="shrink-0 text-foreground underline-offset-2 hover:underline"
        >
          {action.label}
        </button>
      )}
    </div>
  );
}

/** "Working for 12s" while a turn runs, ticking once a second only while it shows. */
export function TranscriptNow({ since, label = "Working for" }: { since: number; label?: string }) {
  const now = useSecond();
  return <TranscriptStatusLine icon="loader-circle" label={`${label} ${workingFor(now - since)}`} />;
}

function useSecond() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

/** How long a turn took, as T3 Code's `formatDuration` (packages/shared/src/orchestrationTiming.ts): "63ms", "9.2s",
 * "12s", "1m 5s", "1h 2m 3s". */
export function duration(ms: number) {
  if (!Number.isFinite(ms) || ms < 0) return "0ms";
  if (ms < 1_000) return `${Math.max(1, Math.round(ms))}ms`;
  if (ms < 10_000) return `${Math.round(ms / 100) / 10}s`;
  // The unit is chosen after rounding, so 59.5 seconds never reads "60s".
  const total = Math.round(ms / 1_000);
  if (total < 60) return `${total}s`;
  const hours = Math.floor(total / 3_600);
  const minutes = Math.floor((total % 3_600) / 60);
  const seconds = total % 60;
  const parts: string[] = [];
  if (hours > 0) parts.push(`${hours}h`);
  if (minutes > 0) parts.push(`${minutes}m`);
  if (seconds > 0 || minutes > 0) parts.push(`${seconds}s`);
  return parts.join(" ");
}

/** The clock of a turn still running, as T3 Code's `formatWorkingTimerNow`: whole seconds, "3s", then "1m 5s". */
export function workingFor(ms: number) {
  const seconds = Math.max(0, Math.floor((Number.isFinite(ms) ? ms : 0) / 1000));
  return seconds < 60 ? `${seconds}s` : duration(seconds * 1000);
}

/** The error that ended the last turn, over the thread in the composer column's width; "Dismiss error" closes it. As
 * T3 Code's ThreadErrorBanner: an error alert on a glass surface, as wide as its text, its first line beside the icon.
 * Its row in the thread is the alert: the banner repeats it without announcing it twice. */
export function TurnErrorBanner({ text, onDismiss }: { text: string; onDismiss: () => void }) {
  return (
    <div className="pointer-events-none absolute inset-x-0 top-0 z-10 flex justify-center">
      <div data-turn-error="" className="pointer-events-auto mx-auto w-fit max-w-[min(48rem,calc(100%-2rem))] pt-3">
        <div className="flex items-start gap-2 rounded-xl border border-danger/32 bg-[color-mix(in_srgb,var(--color-danger)_4%,color-mix(in_srgb,var(--color-surface-raised)_80%,transparent))] px-3.5 py-3 text-sm text-danger shadow-sm backdrop-blur-md">
          <span className="flex h-5 w-4 shrink-0 items-center justify-center">
            <Icon name="circle-alert" className="size-4" />
          </span>
          <p className="line-clamp-3 max-w-max min-w-0 grow basis-[min(10rem,calc(100%-1.5rem))] whitespace-pre-wrap text-danger/80 [overflow-wrap:anywhere]">
            {text}
          </p>
          <button
            type="button"
            aria-label="Dismiss error"
            title="Dismiss error"
            onClick={onDismiss}
            className="ms-auto flex size-6 shrink-0 items-center justify-center rounded-lg text-foreground hover:bg-surface-muted"
          >
            <Icon name="close" className="size-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
}
