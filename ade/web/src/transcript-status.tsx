import { useEffect, useState } from "react";

/** How long a turn has run, ticking once a second only while it shows. */
export function TurnClock({ since }: { since: number }) {
  const now = useSecond();
  return workingFor(now - since);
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
