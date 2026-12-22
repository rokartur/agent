// How the bots' figures move. A figure is a pose of a few numbers, each on a spring that follows its target, so any
// move can break into any other. Its eyes sit on a ball and are drawn as seen from the front: they narrow towards the
// edge and go round the back. What the bot does sets the pose (`poseOf`); a change adds a short move (`changeMove`),
// and at rest one timer has a figure blink or look around now and then. Frames are drawn only while something moves,
// and without an end only for a bot that works. With reduced motion a figure takes its pose at once.
import type { BotStatus } from "./bots-model";
import { bodyOf, eyesOf, figureOf, MIDDLE, outline, POSES, type Body } from "./bots-figures";

/** Lengths are the drawing's units and angles degrees. */
export type Pose = {
  x: number;
  /** Up is less. */
  y: number;
  /** Width and height; a squash widens the figure as it lowers it. */
  wide: number;
  tall: number;
  roll: number;
  /** Turns the body under the eyes, which stay upright: Agent's mark flies to the right. */
  turn: number;
  /** Where the eyes look, from the front: right and up. */
  yaw: number;
  pitch: number;
  /** The height of the eyes on the body, how far right of its middle they are, and their size. */
  eyes: number;
  over: number;
  big: number;
  /** 1 is open, 0 shut. */
  lid: number;
  /** How much of the mark's bars shows. */
  bars: number;
};
export type Eyes = "open" | "joy" | "shut" | "sad";
type Look = { body: Body; eyes: Eyes; pose: Pose };

const REST: Pose = {
  x: 0,
  y: 0,
  wide: 1,
  tall: 1,
  roll: 0,
  turn: 0,
  yaw: 14,
  pitch: 4,
  eyes: 11.2,
  over: 0,
  big: 1,
  lid: 1,
  bars: 0,
};

/** The body, eyes and pose for what a bot does. */
export function poseOf(avatar: number, status: BotStatus, asleep: boolean): Look {
  const { drawing } = figureOf(avatar);
  const own = { body: bodyOf(drawing), pose: { ...REST, eyes: eyesOf(drawing) } };
  const as = (body: Body, eyes: Eyes, pose: Partial<Pose>): Look => ({ body, eyes, pose: { ...REST, ...pose } });
  if (status === "working") return as(POSES.mark, "open", { turn: 90, eyes: 12, over: 2.2, yaw: 0, pitch: 0, bars: 1 });
  if (status === "asks") return as(POSES.bubble, "open", { eyes: 11, yaw: 0, pitch: 0, big: 1.12 });
  if (status === "failed") return as(POSES.puddle, "sad", { eyes: 14.6, yaw: -8, pitch: -4 });
  if (asleep || status === "paused")
    return { ...own, eyes: "shut", pose: { ...own.pose, wide: 1.04, tall: 0.9, roll: 5, yaw: 8, pitch: -8 } };
  return { ...own, eyes: status === "unread" ? "joy" : "open" };
}

/** Keys of a move: after `at` ms the pose's targets change by this much; what a later key leaves out goes home. */
export type Key = { at: number; by?: Partial<Pose>; turns?: number };
const blink = (at = 0): Key[] => [{ at, by: { lid: -1 } }, { at: at + 90 }];
const hop = (height: number, turns = 0): Key[] => [
  { at: 0, by: { wide: 0.14, tall: -0.2, y: 1 } },
  { at: 130, by: { wide: -0.1, tall: 0.12, y: -height }, turns },
  { at: 330, by: { y: 0 } },
  { at: 440, by: { wide: 0.12, tall: -0.14 } },
  { at: 560 },
];

export const MOVES = {
  blink: blink(),
  blinkTwice: [...blink(), ...blink(210)],
  lookLeft: [...blink(), { at: 91, by: { yaw: -40, pitch: 3 } }, { at: 1500, by: { yaw: 8 } }, { at: 2100 }],
  lookUp: [{ at: 0, by: { yaw: 12, pitch: 16, roll: 7 } }, { at: 1400 }],
  tilt: [{ at: 0, by: { roll: -11, yaw: -16 } }, { at: 1100, by: { roll: 6 } }, { at: 1700 }],
  stretch: [
    { at: 0, by: { wide: 0.12, tall: -0.14 } },
    { at: 260, by: { wide: -0.1, tall: 0.13, pitch: 12 } },
    { at: 760 },
  ],
  breathe: [{ at: 0, by: { wide: 0.02, tall: 0.09 } }, { at: 1300 }],
  /** Under the pointer. */
  perk: [{ at: 0, by: { wide: -0.05, tall: 0.09, big: 0.14, y: -0.8 } }, { at: 260 }],
  ask: [...hop(3), { at: 700, by: { roll: 8 } }, { at: 820, by: { roll: -8 } }, { at: 940 }],
  /** Work comes: it draws back and takes off. */
  launch: [
    { at: 0, by: { x: -2.5, wide: -0.16, tall: 0.06, bars: -1 } },
    { at: 190, by: { x: 3.5, wide: 0.16, tall: -0.12 } },
    { at: 420 },
  ],
  /** The work is done: a jump, and the eyes go once around. */
  cheer: hop(5, 1),
  /** A session was dropped on it: it opens up and swallows. */
  catch: [
    { at: 0, by: { tall: 0.2, wide: 0.08, y: -2, big: 0.3 } },
    { at: 150, by: { tall: -0.26, wide: 0.24, y: 1, lid: -0.8 } },
    { at: 300, by: { tall: 0.12, wide: -0.08, y: -2 } },
    { at: 440, by: { tall: -0.08, wide: 0.08 } },
    { at: 560 },
  ],
  shake: [
    { at: 0, by: { roll: 12, wide: -0.1 } },
    { at: 90, by: { roll: -12, wide: -0.1 } },
    { at: 180, by: { roll: 8 } },
    { at: 270 },
  ],
  wake: [...blink(), { at: 160, by: { wide: -0.1, tall: 0.16, pitch: 12 } }, { at: 560 }],
} as const satisfies Record<string, readonly Key[]>;
export type Move = keyof typeof MOVES;

/** What a figure at rest does when its turn comes; `chance` is from 0 to 1. A working one has its own motion. */
export function restingMove(status: BotStatus, asleep: boolean, chance: number): Move | null {
  if (status === "working") return null;
  if (status === "asks") return "ask";
  if (status === "failed") return "blink";
  if (asleep || status === "paused") return "breathe";
  if (status === "unread") return chance < 0.7 ? "tilt" : "stretch";
  const moves = ["blink", "blink", "blinkTwice", "lookLeft", "lookUp", "tilt", "stretch"] as const;
  return moves[Math.min(moves.length - 1, Math.floor(chance * moves.length))]!;
}

/** What a figure does as its bot goes from one status to another. */
export function changeMove(from: BotStatus, to: BotStatus): Move | null {
  if (from === to) return null;
  if (to === "working") return "launch";
  if (to === "failed") return "shake";
  if (to === "asks") return "ask";
  if (to === "unread") return "cheer";
  // It woke up, or its question was answered.
  return to === "idle" && from !== "unread" ? "wake" : null;
}

/** How stiff each spring is, and how soon it rests: below 1 it swings past its target once. */
const SPRINGS: Record<keyof Pose | "mix", readonly [stiff: number, rest: number]> = {
  x: [320, 0.6],
  y: [420, 0.62],
  wide: [420, 0.5],
  tall: [420, 0.5],
  roll: [260, 0.5],
  turn: [170, 0.75],
  yaw: [150, 0.9],
  pitch: [150, 0.9],
  eyes: [220, 0.8],
  over: [220, 0.8],
  big: [300, 0.6],
  lid: [2600, 1],
  bars: [90, 1],
  mix: [210, 0.62],
};
const KEYS = Object.keys(REST) as (keyof Pose)[];
type Spring = { at: number; speed: number };

const EYE_ANGLE = 20;
const BALL = 8.2;
/** In flight the ball is the head of the mark alone. */
const SMALL_BALL = 6.4;
/** Each kind of eye around its own middle, and the width of its line. */
const EYES: Record<Eyes, readonly [path: string, line: number]> = {
  open: ["M0-1.35V1.35", 2.5],
  joy: ["M-1.7.9Q0-2.3 1.7.9", 1.5],
  shut: ["M-1.7-.3Q0 1.3 1.7-.3", 1.4],
  sad: ["M0-.5V.5", 2.4],
};

/** Everything a frame draws, by the pose and, for a bot that works, by its clock in seconds. */
export function drawing(look: { rays: Body; eyes: Eyes; pose: Pose }, clock: number) {
  const { pose, eyes } = look;
  const flies = Math.max(0, Math.min(1, pose.bars));
  const y = pose.y + flies * 0.45 * Math.sin(clock * 7);
  const roll = pose.roll + flies * 2.5 * Math.sin(clock * 2.3);
  // It reads: slowly to one side and quicker back. Every few lines the eyes go once around.
  const line = (clock / 1.7) % 1;
  const lap = (clock / 6.8) % 1;
  const round = lap > 0.88 ? ((1 - Math.cos(((lap - 0.88) / 0.12) * Math.PI)) / 2) * 360 : 0;
  const yaw = pose.yaw + flies * ((line < 0.75 ? line / 0.75 : (1 - line) / 0.25) * 40 - 14 + round);
  const [path, width] = EYES[eyes];
  const rad = Math.PI / 180;
  const ball = BALL + (SMALL_BALL - BALL) * flies;
  return {
    body: outline(look.rays),
    turn: `rotate(${pose.turn.toFixed(2)} 12 12)`,
    // Squashed on its feet, leaned about its middle.
    figure: `translate(${pose.x.toFixed(3)} ${y.toFixed(3)}) rotate(${roll.toFixed(2)} 12 14) translate(12 22) scale(${pose.wide.toFixed(3)} ${pose.tall.toFixed(3)}) translate(-12 -22)`,
    eyes: [-1, 1].map((side) => {
      const angle = (yaw + side * EYE_ANGLE) * rad;
      const facing = Math.cos(angle);
      const x = MIDDLE + pose.over + ball * Math.sin(angle) * Math.cos(pose.pitch * rad);
      const at = pose.eyes - ball * Math.sin(pose.pitch * rad);
      const lean = eyes === "sad" ? side * 24 : 0;
      const lid = Math.max(0.12, Math.min(1.15, pose.lid));
      return {
        path,
        width,
        place: `translate(${x.toFixed(2)} ${at.toFixed(2)}) scale(${(Math.max(0, facing) * pose.big).toFixed(3)} ${(lid * pose.big).toFixed(3)}) rotate(${lean})`,
        shown: facing > 0.08 ? 1 : 0,
      };
    }),
    // The bars leave the head, fall behind it and fade, as they do in the mark.
    bars: [0, 1, 2].map((index) => {
      const fall = (clock * 1.15 + index / 3 + 0.08) % 1;
      return {
        y: (14.4 + fall * 8.6).toFixed(2),
        opacity: (flies * 0.85 * (1 - fall) * Math.min(1, fall * 8 + 0.4)).toFixed(3),
      };
    }),
  };
}

/** One figure on the screen. */
class Actor {
  status: BotStatus;
  asleep: boolean;
  avatar: number;
  /** In the window, by the timer's last look. */
  seen = true;
  /** Its springs are at rest; a bot that works goes on by its clock. */
  rests = true;
  private look: Look;
  private springs = Object.fromEntries(KEYS.map((key) => [key, { at: 0, speed: 0 }])) as Record<keyof Pose, Spring>;
  private from: Body;
  private mix: Spring = { at: 1, speed: 0 };
  private eyes: Eyes;
  private keys: { at: number; by: Partial<Pose> }[] = [];
  private by: Partial<Pose> = {};
  /** Where the pointer has the eyes, over where the pose has them. */
  private gaze: { yaw: number; pitch: number } | null = null;
  private turns = 0;
  /** Seconds of work, from a start of its own, so that no two bots move as one. */
  private clock = Math.random() * 5;
  private time = 0;

  constructor(
    readonly svg: SVGSVGElement,
    avatar: number,
    status: BotStatus,
    asleep: boolean,
  ) {
    [this.avatar, this.status, this.asleep] = [avatar, status, asleep];
    this.look = poseOf(avatar, status, asleep);
    [this.from, this.eyes] = [this.look.body, this.look.eyes];
    this.settle();
  }

  /** Takes the pose at once. */
  settle() {
    [this.keys, this.by, this.gaze, this.turns, this.rests] = [[], {}, null, 0, true];
    for (const key of KEYS) this.springs[key] = { at: this.look.pose[key], speed: 0 };
    this.mix = { at: 1, speed: 0 };
    this.eyes = this.look.eyes;
    this.draw();
  }

  become(avatar: number, status: BotStatus, asleep: boolean) {
    const move = changeMove(this.status, status);
    [this.from, this.mix] = [this.rays(), { at: 0, speed: 0 }];
    [this.avatar, this.status, this.asleep] = [avatar, status, asleep];
    this.look = poseOf(avatar, status, asleep);
    this.gaze = null;
    if (still()) this.settle();
    else if (move) this.play(move);
    this.rests = false;
    wake(this);
  }

  play(move: Move) {
    const keys: readonly Key[] = MOVES[move];
    this.keys = keys.map(({ at, by = {} }) => ({ at: this.time + at, by }));
    for (const { turns = 0 } of keys) this.turns += turns;
    this.by = {};
    this.rests = false;
    wake(this);
  }

  /** The pointer has its eyes. */
  get led() {
    return this.gaze !== null;
  }

  /** Has the eyes follow a point of the window; null lets them go home. */
  follow(point: { x: number; y: number } | null) {
    const free = this.status === "idle" || this.status === "unread" || this.status === "asks";
    if (!point || !free || this.asleep) {
      if (!this.gaze) return;
      [this.gaze, this.rests] = [null, false];
      wake(this);
      return;
    }
    const box = this.svg.getBoundingClientRect();
    const [dx, dy] = [point.x - box.x - box.width / 2, point.y - box.y - box.height / 2];
    // Turned further the farther the pointer is, up to where both eyes still show.
    const bend = (length: number, most: number) => (most * length) / (Math.abs(length) + 60);
    this.gaze = { yaw: bend(dx, 52), pitch: bend(-dy, 30) };
    this.rests = false;
    wake(this);
  }

  private rays(): Body {
    if (this.mix.at === 1) return this.look.body;
    return this.look.body.map((ray, index) => {
      const from = this.from[index]!;
      return Math.max(1, from + (ray - from) * this.mix.at);
    });
  }

  /** Moves on by `ms`. */
  step(ms: number) {
    this.time += ms;
    while (this.keys.length && this.keys[0]!.at <= this.time) this.by = this.keys.shift()!.by;
    // Other eyes come in behind a blink.
    if (this.eyes !== this.look.eyes && this.springs.lid.at < 0.25) this.eyes = this.look.eyes;
    let rests = !this.keys.length;
    const spring = (state: Spring, key: keyof typeof SPRINGS, goal: number, enough: number) => {
      const [stiff, rest] = SPRINGS[key];
      const damp = 2 * rest * Math.sqrt(stiff);
      for (let left = ms / 1000; left > 1e-6; left -= 1 / 240) {
        const dt = Math.min(left, 1 / 240);
        state.speed += (stiff * (goal - state.at) - damp * state.speed) * dt;
        state.at += state.speed * dt;
      }
      if (Math.abs(goal - state.at) < enough && Math.abs(state.speed) < enough * 20)
        [state.at, state.speed] = [goal, 0];
      else rests = false;
    };
    for (const key of KEYS) {
      let goal = this.look.pose[key] + (this.by[key] ?? 0);
      if (this.gaze && key === "yaw") goal = this.gaze.yaw;
      if (this.gaze && key === "pitch") goal = this.gaze.pitch;
      if (key === "yaw") goal += this.turns * 360;
      if (key === "lid" && this.eyes !== this.look.eyes) goal = 0;
      spring(
        this.springs[key],
        key,
        goal,
        key === "yaw" || key === "pitch" || key === "roll" || key === "turn" ? 0.2 : 0.004,
      );
    }
    spring(this.mix, "mix", 1, 0.004);
    if (rests && this.turns) {
      this.springs.yaw.at -= this.turns * 360;
      this.turns = 0;
    }
    if (this.status === "working") this.clock += ms / 1000;
    this.rests = rests;
    this.draw();
  }

  private draw() {
    const pose = Object.fromEntries(KEYS.map((key) => [key, this.springs[key].at])) as Pose;
    paint(this.svg, drawing({ rays: this.rays(), eyes: this.eyes, pose }, this.clock));
  }
}

/** Writes a frame on the elements `Figure` made. */
function paint(svg: SVGSVGElement, frame: ReturnType<typeof drawing>) {
  const figure = svg.firstElementChild!;
  const [bars, body, ...eyes] = figure.children;
  figure.setAttribute("transform", frame.figure);
  bars!.setAttribute("transform", frame.turn);
  body!.setAttribute("transform", frame.turn);
  body!.setAttribute("d", frame.body);
  for (const [index, { y, opacity }] of frame.bars.entries()) {
    const bar = bars!.children[index]!;
    bar.setAttribute("y", y);
    bar.setAttribute("opacity", opacity);
  }
  for (const [index, { path, width, place, shown }] of frame.eyes.entries()) {
    const eye = eyes[index]!;
    eye.setAttribute("d", path);
    eye.setAttribute("stroke-width", String(width));
    eye.setAttribute("transform", place);
    eye.setAttribute("opacity", String(shown));
  }
}

const actors = new Map<SVGSVGElement, Actor>();
const moving = new Set<Actor>();
/** The effective setting, the system's included (`appearance-apply.ts`). */
const still = () => document.documentElement.dataset["reducedMotion"] === "true";

let frame = 0;
let last = 0;
function wake(actor: Actor) {
  if (still()) return;
  moving.add(actor);
  if (frame) return;
  last = performance.now();
  frame = requestAnimationFrame(draw);
}
function draw(now: number) {
  frame = 0;
  const ms = Math.max(0, Math.min(50, now - last));
  // Work alone is drawn at half the rate; a move gets every frame.
  if (ms >= 30 || [...moving].some((actor) => !actor.rests)) {
    last = now;
    for (const actor of moving) {
      if (still()) actor.settle();
      else actor.step(ms);
      if (still() || (actor.rests && (actor.status !== "working" || !actor.seen))) moving.delete(actor);
    }
  }
  if (moving.size) frame = requestAnimationFrame(draw);
}

let timer: ReturnType<typeof setTimeout> | undefined;
function wait() {
  timer = setTimeout(
    () => {
      wait();
      if (document.hidden || still()) return;
      const all = [...actors.values()].flatMap((actor) => {
        const box = actor.svg.getBoundingClientRect();
        actor.seen = box.width > 0 && box.bottom > 0 && box.top < window.innerHeight;
        if (!actor.seen) return [];
        // Back in sight, or motion is on again.
        if (actor.status === "working") wake(actor);
        const move = actor.rests && !actor.led && restingMove(actor.status, actor.asleep, Math.random());
        return move ? [{ actor, move }] : [];
      });
      // Those that wait for the user share a third of the turns, so one asks now and then and ten do not jump at once.
      const asking = all.filter(({ move }) => move === "ask");
      const others = all.filter(({ move }) => move !== "ask");
      const pool = Math.random() < 0.34 ? asking : others;
      const next = pool[Math.floor(Math.random() * pool.length)];
      next?.actor.play(next.move);
    },
    900 + Math.random() * 1600,
  );
}

/** How near the pointer comes before a figure looks at it. */
const NEAR = 170;
let moved = 0;
let idle: ReturnType<typeof setTimeout> | undefined;
let under: Element | null = null;
const leave = () => {
  for (const actor of actors.values()) actor.follow(null);
};
function onPointer(event: MouseEvent) {
  if (still() || event.timeStamp - moved < 30) return;
  moved = event.timeStamp;
  clearTimeout(idle);
  idle = setTimeout(leave, 2500);
  const over = event.target instanceof Element ? event.target.closest("button") : null;
  for (const actor of actors.values()) {
    const box = actor.svg.getBoundingClientRect();
    const far = Math.hypot(event.clientX - box.x - box.width / 2, event.clientY - box.y - box.height / 2);
    actor.follow(far < NEAR ? { x: event.clientX, y: event.clientY } : null);
    if (over && over !== under && over.contains(actor.svg) && actor.rests) actor.play("perk");
  }
  under = over;
}

/** Has the living figures inside `where` make a move, as an answer to something the user did. */
export function react(where: Element | null | undefined, move: Move) {
  if (!where || still()) return;
  for (const actor of actors.values()) if (where.contains(actor.svg)) actor.play(move);
}

/** Has the figure live as its bot does, until `drop`. */
export function enliven(svg: SVGSVGElement, avatar: number, status: BotStatus, asleep: boolean) {
  const actor = new Actor(svg, avatar, status, asleep);
  if (!actors.size) {
    wait();
    document.addEventListener("pointermove", onPointer, { passive: true });
    // A drag sends no pointer events: the figures watch what is carried past them all the same.
    document.addEventListener("dragover", onPointer, { passive: true });
  }
  actors.set(svg, actor);
  if (status === "working") wake(actor);
  return {
    become: (...now: [avatar: number, status: BotStatus, asleep: boolean]) => actor.become(...now),
    drop: () => {
      actors.delete(svg);
      moving.delete(actor);
      if (actors.size) return;
      clearTimeout(timer);
      clearTimeout(idle);
      document.removeEventListener("pointermove", onPointer);
      document.removeEventListener("dragover", onPointer);
    },
  };
}
