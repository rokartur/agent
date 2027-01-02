import { cn } from "cn";
import type { ReactNode } from "react";
import { useLocale, type LocaleState } from "./internationalization";
import { Tip } from "./tooltip";

/** How what shows only on hover of its row comes, and goes faster. */
export const HOVERED =
  "transition-opacity duration-(--duration-instant) ease-exit group-hover:duration-(--duration-fast) group-hover:ease-enter";

/** Under a message, shown on hover or focus: a prompt's at its bubble's end after the time it was sent, a reply's under
 * its start with the time last, as T3 Code's user and assistant message meta rows. `always` keeps them in sight, as
 * T3 Code does under what follows a turn's last reply. */
export function RowActions({
  side,
  at,
  always = false,
  status,
  children,
}: {
  side: "start" | "end";
  at?: number;
  always?: boolean;
  /** Why the reply is not whole. */
  status?: string;
  children: ReactNode;
}) {
  return (
    <div
      data-find-ignore=""
      className={cn(
        "flex items-center gap-2 text-xs tabular-nums",
        !always && [
          HOVERED,
          "opacity-0 group-hover:opacity-100 focus-within:opacity-100 has-aria-expanded:opacity-100 pointer-coarse:opacity-100",
        ],
        side === "end" ? "ms-auto mt-1 w-full max-w-[80%] justify-end pe-1" : "px-1",
        side === "start" && (always ? "mt-0.5" : "mt-1.5"),
      )}
    >
      {side === "end" && at !== undefined && <Clock at={at} />}
      {status && (
        <span className="rounded-full border border-border/70 px-1.5 py-0.5 font-mono text-[10px] leading-none text-muted">
          {status}
        </span>
      )}
      {side === "end" ? <span className="flex items-center gap-0.5">{children}</span> : children}
      {side === "start" && at !== undefined && <Clock at={at} />}
    </div>
  );
}

/** When a message came, with its whole date in the tooltip and `detail` under it. */
export function Clock({ at, detail }: { at: number; detail?: string }) {
  const locale = useLocale();
  const whole = new Date(at).toLocaleString(locale.formattingLocale, { dateStyle: "full", timeStyle: "medium" });
  return (
    <Tip
      label={
        <>
          {whole}
          {detail && <span className="block">{detail}</span>}
        </>
      }
    >
      <time
        aria-label={whole}
        dateTime={new Date(at).toISOString()}
        className="shrink-0 text-xs text-muted tabular-nums"
      >
        {clock(at, locale)}
      </time>
    </Tip>
  );
}

/** T3 Code's stamp: the time on its day, "yesterday at" it, or after the date. */
function clock(at: number, locale: LocaleState, now = Date.now()) {
  const date = new Date(at);
  const time = locale.time(date);
  const day = (when: Date) => Math.floor((when.getTime() - when.getTimezoneOffset() * 60_000) / 86_400_000);
  const today = new Date(now);
  const days = day(today) - day(date);
  if (days <= 0) return time;
  if (days === 1) return locale.translate("yesterday at {time}", { time });
  const year = date.getFullYear() === today.getFullYear() ? {} : { year: "numeric" as const };
  return `${date.toLocaleDateString(locale.formattingLocale, { ...year, month: "numeric", day: "numeric" })} ${time}`;
}
