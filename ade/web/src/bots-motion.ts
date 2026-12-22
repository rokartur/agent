// How the bots' figures move. A working bot's figure runs in CSS for as long as it works (`bots.css`). Everything else
// is a short move played once, so a window at rest draws nothing: one timer picks a figure every few seconds and has
// it blink, look around, sleep or ask for attention, and a figure whose bot changes answers with a move of its own.
import type { BotStatus } from "./bots-model";

type Part = "all" | "head" | "face" | "bar";
/** One part's share of a move. Lengths are the drawing's units, about a pixel at 22 px. */
type Step = { part: Part; frames: Keyframe[]; ms: number };
export type Move = Step[];

const up = (...heights: number[]): Keyframe[] =>
  heights.map((height) => ({ transform: `translateY(${-height}px)`, easing: "ease-in-out" }));
const across = (...places: number[]): Keyframe[] => places.map((place) => ({ transform: `translateX(${place}px)` }));

/** The head jumps and pulls the bars after it, each less than the one above, like a spring. */
const hop = (height: number): Move => [
  { part: "head", frames: up(0, -0.5, height, 0, height * 0.4, 0), ms: 620 },
  { part: "bar", frames: up(0, 0, height, 0, height * 0.4, 0), ms: 620 },
];
const shut = { transform: "scaleY(0.1)" };
const open = { transform: "scaleY(1)" };

export const MOVES = {
  blink: [{ part: "face", frames: [open, shut, open], ms: 170 }],
  blinkTwice: [{ part: "face", frames: [open, shut, open, open, shut, open], ms: 420 }],
  look: [{ part: "face", frames: across(0, -1.8, -1.8, -1.8, 0.6, 0.6, 0), ms: 1500 }],
  breathe: [{ part: "head", frames: up(0, -1, 0), ms: 2600 }],
  ask: hop(1.8),
  cheer: hop(2.6),
  shake: [{ part: "all", frames: across(0, -1.5, 1.5, -1.2, 1.2, 0), ms: 380 }],
} as const satisfies Record<string, Move>;

/** What a figure at rest does when its turn comes; `chance` is from 0 to 1. A working one has its own motion. */
export function restingMove(status: BotStatus, asleep: boolean, chance: number): keyof typeof MOVES | null {
  if (status === "working" || status === "failed") return null;
  if (status === "asks") return "ask";
  if (asleep) return "breathe";
  return chance < 0.55 ? "blink" : chance < 0.7 ? "blinkTwice" : "look";
}

/** What a figure does as its bot goes from one status to another. */
export function changeMove(from: BotStatus, to: BotStatus): keyof typeof MOVES | null {
  if (from === to) return null;
  if (to === "failed") return "shake";
  if (to === "asks") return "ask";
  // Its work is done, or it woke up.
  if (to === "unread" || from === "paused") return "cheer";
  return null;
}

/** The bars follow the head by this much, from the top one down. */
const FOLLOW = [0.6, 0.3, 0];

export function play(figure: SVGSVGElement, name: keyof typeof MOVES) {
  // The effective setting, the system's included (`appearance-apply.ts`).
  if (document.hidden || document.documentElement.dataset["reducedMotion"] === "true") return;
  for (const { part, frames, ms } of MOVES[name] as Move) {
    if (part === "all") figure.animate(frames, ms);
    else if (part !== "bar") figure.querySelector(`.bots-${part}-of`)?.animate(frames, ms);
    else
      figure.querySelectorAll(".bots-bar-of").forEach((bar, index) => {
        const share = FOLLOW[index] ?? 0;
        const own = frames.map((frame) => ({
          ...frame,
          transform: String(frame["transform"]).replace(/-?[\d.]+/, (length) => String(Number(length) * share)),
        }));
        if (share) bar.animate(own, ms);
      });
  }
}

const figures = new Set<SVGSVGElement>();
let timer: ReturnType<typeof setTimeout> | undefined;

function wait() {
  timer = setTimeout(
    () => {
      wait();
      const all = [...figures].flatMap((figure) => {
        const status = figure.dataset["does"] as BotStatus;
        const name = restingMove(status, "asleep" in figure.dataset, Math.random());
        return name ? [{ figure, name }] : [];
      });
      // A bot that waits for the user gets every other turn, however many there are.
      const asking = all.filter(({ name }) => name === "ask");
      const pool = asking.length && Math.random() < 0.5 ? asking : all;
      const next = pool[Math.floor(Math.random() * pool.length)];
      if (next) play(next.figure, next.name);
    },
    1200 + Math.random() * 2000,
  );
}

/** Has the figure move now and then until the returned function is called. */
export function enliven(figure: SVGSVGElement) {
  figures.add(figure);
  if (figures.size === 1) wait();
  return () => {
    figures.delete(figure);
    if (!figures.size) clearTimeout(timer);
  };
}
