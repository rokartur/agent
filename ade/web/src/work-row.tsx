import { cn } from "cn";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { Clock } from "./message-actions";
import { ease, ms, pauseOffscreen, play } from "./motion";
import "./work-row.css";

export const WORK_FOCUS =
  "rounded-md focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/70 focus-visible:outline-none";

/** How the chevron of what opens turns. */
export const CHEVRON = "transition-[rotate] duration-(--duration-standard) ease-spring";

type Props = {
  icon: IconName;
  label: ReactNode;
  /** What the label is about, such as a call: the label of another one takes its place with a move. */
  about?: string;
  /** A line over the row, with an icon of its own: the thought of a turn under way. */
  above?: { icon: IconName; label: ReactNode };
  failed?: boolean;
  /** Runs the shine over the text, or over the icon too. */
  live?: "text" | "row";
  /** When it came, on hover. */
  at?: number;
  /** Shown on hover while closed, as T3 Code's entries have it and its groups do not. */
  chevron?: boolean;
  /** A row of an open group, whose list spaces it. */
  grouped?: boolean;
  /** Lets the label take more lines than one. */
  wrap?: boolean;
  open?: boolean;
  onClick?: () => void;
  /** What a screen reader hears of a failed call, whose only mark is its icon's color. */
  failedLabel?: string;
};

/** One line of an agent's work in T3 Code's geometry (components/chat/WorkLog.tsx): an icon in a 24px slot, its text on
 * one line, and on hover its time. */
export function WorkRow({ above, at, chevron, grouped, open, onClick, failedLabel, ...line }: Props) {
  const row = (
    <>
      {above && <Line icon={above.icon} label={<span className="line-clamp-4">{above.label}</span>} wrap />}
      <Line {...line}>
        {at !== undefined && (
          <span className="pointer-events-none absolute me-1 shrink-0 leading-6 opacity-0 group-focus-within/work:pointer-events-auto group-focus-within/work:static group-focus-within/work:opacity-100 group-hover/work:pointer-events-auto group-hover/work:static group-hover/work:opacity-100 group-focus-visible/work:static group-focus-visible/work:opacity-100">
            <Clock at={at} />
          </span>
        )}
        {chevron && (
          <span
            className={cn(
              "flex size-4 shrink-0 items-center justify-center",
              !open &&
                "opacity-0 transition-opacity group-hover/work:opacity-100 group-focus-visible/work:opacity-100 pointer-coarse:opacity-100",
            )}
          >
            <Icon name="chevron-right" className={cn("size-3 text-muted opacity-70", CHEVRON, open && "rotate-90")} />
          </span>
        )}
      </Line>
    </>
  );
  const shape = cn(
    "group/work relative block w-full min-w-0 rounded-md px-0.5 text-start text-sm leading-[1.625] select-none",
    !grouped && "py-0.5",
  );
  if (!onClick) return <div className={shape}>{row}</div>;
  return (
    <button
      type="button"
      aria-expanded={open}
      aria-label={line.failed ? failedLabel : undefined}
      onClick={onClick}
      className={cn(shape, WORK_FOCUS, "cursor-pointer")}
    >
      {row}
    </button>
  );
}

function Line({
  icon,
  label,
  about,
  failed = false,
  live,
  wrap = false,
  children,
}: Pick<Props, "icon" | "label" | "about" | "failed" | "live" | "wrap"> & { children?: ReactNode }) {
  const { text, gone, before } = useTurnover(about, label);
  const glyph = (color: string) => (
    <span className="flex size-6 shrink-0 items-center justify-center">
      <Icon name={icon} className={color} />
    </span>
  );
  const line = cn("flex min-h-6 min-w-0 gap-1.5", wrap ? "items-start" : "items-center");
  return (
    <span className={line}>
      <span className="flex min-w-0 flex-1">
        <span className={cn(line, "relative overflow-hidden")}>
          {glyph(failed ? "work-failed" : "text-muted")}
          {before !== null && (
            <span
              ref={gone}
              aria-hidden="true"
              data-find-ignore=""
              // Beside the icon, where the label stands.
              className="absolute start-7.5 end-0 truncate text-muted opacity-0"
            >
              {before}
            </span>
          )}
          <span ref={text} className={cn("relative min-w-0 text-muted", wrap ? "wrap-anywhere" : "truncate")}>
            {label}
            {live === "text" && (
              <Shine>
                <span className="block truncate">{label}</span>
              </Shine>
            )}
          </span>
          {live === "row" && (
            <Shine>
              <span className={line}>
                {glyph("text-foreground")}
                <span className="min-w-0 truncate">{label}</span>
              </span>
            </Shine>
          )}
        </span>
      </span>
      {children}
    </span>
  );
}

/** The label shown before this one, while it goes. */
function useTurnover(about: string | undefined, label: ReactNode) {
  const text = useRef<HTMLSpanElement>(null);
  const gone = useRef<HTMLSpanElement>(null);
  const latest = useRef(label);
  const [turn, setTurn] = useState<{ about?: string; before: ReactNode }>({ about, before: null });
  if (turn.about !== about) setTurn({ about, before: latest.current });
  latest.current = label;
  useLayoutEffect(() => {
    if (turn.before === null) return;
    const done = () => setTurn((now) => (now === turn ? { ...now, before: null } : now));
    const timing = { duration: ms.fast, ease: ease.enter };
    play(text.current!, [{ opacity: 0, translate: "0 4px" }, {}], timing);
    const going = play(gone.current!, [{ opacity: 1 }, { opacity: 0, translate: "0 -4px" }], timing);
    if (going) going.onfinish = done;
    else done();
  }, [turn]);
  return { text, gone, before: turn.before };
}

export function Shine({ children }: { children: ReactNode }) {
  return (
    <span ref={pauseOffscreen} aria-hidden="true" data-find-ignore="" className="work-shine">
      <span>{children}</span>
    </span>
  );
}

/** How near its end a scrolled text counts as read to the end, so new lines keep it there. */
const LIVE_EDGE = 4;

/** What stands under an open row, at its text. `follow` keeps the newest lines in sight. */
export function WorkDetails({ follow = false, children }: { follow?: boolean; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  useLayoutEffect(() => {
    if (follow && atEnd.current) box.current!.scrollTop = box.current!.scrollHeight;
  });
  return (
    <div
      ref={box}
      onScroll={({ currentTarget: { scrollHeight, scrollTop, clientHeight } }) => {
        atEnd.current = scrollHeight - scrollTop - clientHeight <= LIVE_EDGE;
      }}
      className="ms-7 flex max-h-96 cursor-auto flex-col gap-3 overflow-auto px-0.5 py-1 text-sm text-foreground select-text"
    >
      {children}
    </div>
  );
}
