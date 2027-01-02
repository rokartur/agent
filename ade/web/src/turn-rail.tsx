import { cn } from "cn";
import { AnimatePresence, motion } from "motion/react";
import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { arriving, ease, ms, play } from "./motion";
import type { Row } from "./thread";
import { plainText } from "./tool-summary";
import { Tip } from "./tooltip";
import { stepTurn } from "./transcript-model";
import { lastReply, markCount, markOf, turnUnder } from "./turn-rail-model";

const SCALES = ["scale-x-100", "scale-x-[0.667]", "scale-x-[0.417]"];

/** T3 Code's TimelineMinimap: a strip per prompt on a rail centred in the margin left of the chat column, 8px apart up to
 * the height left free, each lit while its turn is on screen. The turn under the pointer shows in a card, and a click
 * goes to it. In a margin under 48px the rail shows only on hover. It centres in `frame`, the window's height: T3 Code's
 * timeline runs under its composer, so its rail centres on the window. Adapted from T3 Code,
 * apps/web/src/components/chat/TimelineMinimap.tsx and MessagesTimeline.logic.ts at
 * 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
 * public/licenses/t3-code-MIT.txt. */
export function TurnRail(props: {
  list: readonly Row[];
  starts: readonly number[];
  top: number;
  bottom: number;
  gutter: number;
  frame: { top: number; height: number };
  onPick: (ix: number) => void;
}) {
  return props.starts.length < 2 ? null : <Rail {...props} />;
}

function Rail({ list, starts, top, bottom, gutter, frame, onPick }: Parameters<typeof TurnRail>[0]) {
  const t = useTranslation();
  const rail = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(0);
  const [pointed, setPointed] = useState<number | null>(null);
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([entry]) => setHeight(entry.contentRect.height));
    observer.observe(rail.current!);
    return () => observer.disconnect();
  }, []);

  const last = starts.length - 1;
  const active = pointed === null ? null : Math.min(pointed, last);
  const turnEnd = (n: number) => (n < last ? starts[n + 1] : list.length);
  const shown = Math.max(
    0,
    starts.findLastIndex((start) => start <= top),
  );
  const card = useRef<HTMLDivElement>(null);
  const placed = useRef<{ card: HTMLElement; top: number } | null>(null);
  useLayoutEffect(() => {
    const node = card.current;
    const was = placed.current;
    placed.current = node && { card: node, top: node.offsetTop };
    if (!node || was?.card !== node || was.top === node.offsetTop) return;
    const from = was.top - node.offsetTop + new DOMMatrix(getComputedStyle(node).transform).m42;
    for (const running of node.getAnimations()) running.cancel();
    play(node, [{ transform: `translateY(${from}px)` }, { transform: "none" }], {
      duration: ms.standard,
      ease: ease.spring,
    });
  }, [active]);

  const marks = markCount(starts.length, height);
  const lit = new Set<number>();
  for (let n = 0; n <= last; n++) if (starts[n] <= bottom && turnEnd(n) > top) lit.add(markOf(n, starts.length, marks));
  const activeMark = active === null ? null : markOf(active, starts.length, marks);

  const promptOf = (n: number) => {
    const row = list[starts[n]];
    return (row.kind === "user" && plainText(row.text)) || t("User message");
  };
  const under = (event: React.MouseEvent<HTMLElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    return turnUnder(event.clientY - box.top, box.height, starts.length);
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    const at = active ?? shown;
    const next = { ArrowUp: Math.max(0, at - 1), ArrowDown: Math.min(last, at + 1), Home: 0, End: last, Escape: null }[
      event.key
    ];
    if (next === undefined || (next === null && active === null)) return;
    event.preventDefault();
    event.stopPropagation();
    setPointed(next);
  };

  // T3 Code's hit strip: 32px in from the edge, up to 40px wide; in a narrow margin 8px at the edge.
  const strip = gutter < 46 ? { left: 0, width: Math.min(8, gutter) } : { left: 32, width: Math.min(40, gutter - 32) };
  const reach = strip.width >= 14;
  const reply = active === null ? "" : plainText(lastReply(list, starts[active], turnEnd(active)));
  return (
    <div
      className={cn(
        "pointer-events-none absolute left-0 z-20 w-18 select-none",
        gutter < 48 &&
          "opacity-0 transition-opacity duration-(--duration-fast) hover:opacity-100 focus-within:opacity-100",
      )}
      style={frame}
    >
      <div
        ref={rail}
        className="pointer-events-auto absolute top-1/2 -translate-y-1/2"
        style={{
          height: `min(${Math.max(1, last * 8)}px, max(4rem, calc(100% - 14.75rem)))`,
          left: strip.left,
          width: strip.width,
        }}
      >
        <StepButton by={-1} target={stepTurn(starts, top, -1)} reach={reach} onPick={onPick} />
        <button
          type="button"
          aria-label={t("Jump to message: {text}", { text: active === null ? t("User message") : promptOf(active) })}
          onPointerMove={(event) => setPointed(under(event))}
          onPointerLeave={() => setPointed(null)}
          // The press leaves the keys where they are, in the composer or the thread.
          onMouseDown={(event) => event.preventDefault()}
          onFocus={() => setPointed((now) => now ?? shown)}
          onBlur={() => setPointed(null)}
          onKeyDown={onKeyDown}
          onClick={(event) => onPick(starts[event.detail === 0 ? (active ?? shown) : under(event)])}
          className="absolute inset-0 cursor-pointer before:absolute before:inset-x-0 before:-inset-y-1 focus-visible:ring-2 focus-visible:ring-ring/70 focus-visible:outline-none focus-visible:ring-inset"
        />
        {Array.from({ length: marks }, (_, mark) => (
          <span
            key={mark}
            aria-hidden="true"
            style={{ top: `${(mark / (marks - 1)) * 100}%` }}
            className={cn(
              "pointer-events-none absolute left-0 h-0.5 w-6 origin-left -translate-y-1/2 rounded-full transition-[scale] duration-(--duration-standard) ease-spring",
              (activeMark !== null && SCALES[Math.abs(mark - activeMark)]) || "scale-x-[0.333]",
              lit.has(mark) ? "bg-foreground/55" : mark === activeMark ? "bg-muted/60" : "bg-muted/25",
            )}
          />
        ))}
        <AnimatePresence>
          {active !== null && (
            <div
              key="card"
              ref={card}
              aria-hidden="true"
              className="pointer-events-none absolute left-8 -translate-y-1/2"
              style={{ top: `${(active / last) * 100}%` }}
            >
              <motion.div
                initial={{ opacity: 0, x: -4 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, transition: { duration: ms.instant / 1000 } }}
                transition={{ ...arriving, duration: ms.fast / 1000 }}
                className="transcript-glass w-80 rounded-panel border border-border p-3 text-sm leading-5 shadow-floating shadow-black/25"
              >
                <p dir="auto" className="truncate font-medium text-foreground">
                  {promptOf(active)}
                </p>
                {reply && (
                  <p dir="auto" className="mt-1 line-clamp-3 text-muted">
                    {reply}
                  </p>
                )}
              </motion.div>
            </div>
          )}
        </AnimatePresence>
        <StepButton by={1} target={stepTurn(starts, top, 1)} reach={reach} onPick={onPick} />
      </div>
    </div>
  );
}

function StepButton({
  by,
  target,
  reach,
  onPick,
}: {
  by: 1 | -1;
  target: number | null;
  reach: boolean;
  onPick: (ix: number) => void;
}) {
  const t = useTranslation();
  const back = by < 0;
  const label = t(back ? "Previous turn" : "Next turn");
  return (
    <Tip label={label} side={back ? "top" : "bottom"}>
      <button
        type="button"
        aria-label={label}
        disabled={target === null}
        onClick={() => target !== null && onPick(target)}
        className={cn(
          "absolute left-1 z-10 flex size-5 -translate-x-1/2 cursor-pointer items-center justify-center rounded-sm text-foreground/90 opacity-0 transition-opacity duration-(--duration-fast) hover:bg-surface-muted hover:opacity-100 focus-visible:opacity-100 disabled:text-muted",
          back ? "bottom-[calc(100%+6px)]" : "top-[calc(100%+6px)]",
          reach ? "pointer-events-auto" : "pointer-events-none",
        )}
      >
        <Icon name={back ? "chevron-up" : "chevron-down"} className="size-4" />
      </button>
    </Tip>
  );
}
