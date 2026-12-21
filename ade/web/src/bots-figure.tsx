import { FIGURE_COLORS, figureOf, GRID, pixels } from "./bots-figures";

/** A bot's pixel figure. Its name is always beside it, so assistive tech skips the drawing. */
export function Figure({ avatar, size, className }: { avatar: number; size: number; className?: string }) {
  const { drawing, color } = figureOf(avatar);
  return (
    <svg
      aria-hidden
      viewBox={`0 0 ${GRID} ${GRID}`}
      width={size}
      height={size}
      shapeRendering="crispEdges"
      className={className}
      style={{ flex: "none" }}
    >
      <path d={pixels(drawing, "#")} fill={FIGURE_COLORS[color]} />
      <path d={pixels(drawing, "o")} fill="#fff" />
    </svg>
  );
}
