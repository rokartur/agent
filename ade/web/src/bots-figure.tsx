import { useEffect, useRef, useState } from "react";
import { FIGURE_COLORS, figureOf, VIEW } from "./bots-figures";
import type { BotStatus } from "./bots-model";
import { drawing, enliven, poseOf } from "./bots-motion";

const at = (avatar: number, status: BotStatus, asleep: boolean) => {
  const { body, eyes, pose } = poseOf(avatar, status, asleep);
  return drawing({ rays: body, eyes, pose }, 0);
};

/** A bot's figure. Its name is always beside it, so assistive tech skips the drawing. */
export function Figure({
  avatar,
  size,
  status,
  asleep = false,
  offered = false,
  className,
}: {
  avatar: number;
  size: number;
  /** Has the figure live by what its bot does. Without it the figure is still, as in a line of text. */
  status?: BotStatus;
  /** Its bot is paused. */
  asleep?: boolean;
  /** A session is carried over it, and it may have it. */
  offered?: boolean;
  className?: string;
}) {
  const color = FIGURE_COLORS[figureOf(avatar).color];
  const svg = useRef<SVGSVGElement>(null);
  const actor = useRef<ReturnType<typeof enliven>>(null);
  // A living figure is drawn once here; from then on `bots-motion.ts` writes on its elements.
  const [first] = useState(() => at(avatar, status ?? "idle", asleep));
  const frame = status === undefined ? at(avatar, "idle", asleep) : first;
  const now = useRef({ avatar, status, asleep });
  const lives = status !== undefined;
  useEffect(() => {
    const { avatar, status, asleep } = now.current;
    if (!lives || !svg.current || status === undefined) return;
    const made = enliven(svg.current, avatar, status, asleep);
    actor.current = made;
    return () => {
      actor.current = null;
      made.drop();
    };
  }, [lives]);
  useEffect(() => {
    const before = now.current;
    now.current = { avatar, status, asleep };
    if (before.avatar === avatar && before.status === status && before.asleep === asleep) return;
    if (status !== undefined) actor.current?.become(avatar, status, asleep);
  }, [avatar, status, asleep]);
  useEffect(() => actor.current?.offer(offered), [offered]);
  return (
    <svg
      ref={svg}
      aria-hidden
      viewBox={VIEW}
      width={size}
      height={size}
      fill={color}
      className={className}
      data-does={status}
      style={{ flex: "none", overflow: "visible" }}
    >
      {/* Seen only while the bot is glad (`celebrate`). */}
      <circle
        cx="12"
        cy="12"
        r="11"
        fill="none"
        stroke={color}
        strokeWidth="1.4"
        opacity="0"
        style={{ transformBox: "fill-box", transformOrigin: "center" }}
      />
      <g transform={frame.figure}>
        <g transform={frame.turn}>
          {frame.bars.map(({ y, opacity }, index) => (
            <rect key={index} x="2.8" y={y} width="18.4" height="2.3" rx="0.4" opacity={opacity} />
          ))}
        </g>
        <path d={frame.body} transform={frame.turn} />
        <ellipse {...frame.mouth} fill="#fff" />
        {frame.eyes.map(({ path, width, place, shown }, index) => (
          <path
            key={index}
            d={path}
            transform={place}
            opacity={shown}
            fill="none"
            stroke="#fff"
            strokeWidth={width}
            strokeLinecap="round"
          />
        ))}
      </g>
    </svg>
  );
}
