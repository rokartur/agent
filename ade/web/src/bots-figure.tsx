import { ASLEEP, BARS, faceOf, FIGURE_COLORS, figureOf, headOf, VIEW } from "./bots-figures";

/** A bot's figure. Its name is always beside it, so assistive tech skips the drawing. */
export function Figure({
  avatar,
  size,
  asleep,
  className,
}: {
  avatar: number;
  size: number;
  /** Closes the eyes of a paused bot. */
  asleep?: boolean;
  className?: string;
}) {
  const { drawing, color } = figureOf(avatar);
  const fill = FIGURE_COLORS[color];
  return (
    <svg
      aria-hidden
      viewBox={VIEW}
      width={size}
      height={size}
      fill={fill}
      className={className}
      style={{ flex: "none" }}
    >
      {BARS.map(({ y, opacity }) => (
        <rect key={y} className="bots-bar-of" x="4" y={y} width="16" height="2.5" opacity={opacity} />
      ))}
      <path d={headOf(drawing)} stroke={fill} strokeLinejoin="round" />
      <path d={asleep ? ASLEEP : faceOf(drawing)} fill="#fff" />
    </svg>
  );
}
