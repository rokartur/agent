import { useEffect, useRef } from "react";
import { ASLEEP, BARS, faceOf, FIGURE_COLORS, figureOf, headOf, VIEW } from "./bots-figures";
import type { BotStatus } from "./bots-model";
import { changeMove, enliven, play } from "./bots-motion";

/** A bot's figure. Its name is always beside it, so assistive tech skips the drawing. */
export function Figure({
  avatar,
  size,
  status,
  asleep,
  className,
}: {
  avatar: number;
  size: number;
  /** Has the figure move by what its bot does. Without it the figure is still, as in a line of text. */
  status?: BotStatus;
  /** Closes the eyes of a paused bot. */
  asleep?: boolean;
  className?: string;
}) {
  const { drawing, color } = figureOf(avatar);
  const fill = FIGURE_COLORS[color];
  const svg = useRef<SVGSVGElement>(null);
  const moves = status !== undefined;
  useEffect(() => (moves && svg.current ? enliven(svg.current) : undefined), [moves]);
  // Only a change moves it: a row that scrolls into sight has none.
  const before = useRef(status);
  useEffect(() => {
    const move = before.current && status && changeMove(before.current, status);
    before.current = status;
    if (move && svg.current) play(svg.current, move);
  }, [status]);
  return (
    <svg
      ref={svg}
      aria-hidden
      viewBox={VIEW}
      width={size}
      height={size}
      fill={fill}
      className={className}
      data-does={status}
      data-asleep={asleep || undefined}
      style={{ flex: "none", overflow: "visible" }}
    >
      {BARS.map(({ y, opacity }) => (
        <rect key={y} className="bots-bar-of" x="4" y={y} width="16" height="2.5" opacity={opacity} />
      ))}
      <g className="bots-head-of">
        <path d={headOf(drawing)} stroke={fill} strokeLinejoin="round" />
        <path className="bots-face-of" d={asleep ? ASLEEP : faceOf(drawing)} fill="#fff" />
      </g>
    </svg>
  );
}
