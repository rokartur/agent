// How the bots' figures move. A figure is a pose of a few numbers, each on a spring that follows its target, so any
// move can break into any other. Its eyes sit on a ball and are drawn as seen from the front: they narrow towards the
// edge and go round the back. What the bot does sets the pose (`poseOf`); a change adds a short move (`changeMove`),
// and at rest one timer has a figure blink or look around now and then. Frames are drawn only while something moves
// (`bots-loop.ts`), and without an end only for a bot that works. With reduced motion a figure takes its pose at once.
import type { BotStatus } from "./bots-model";
import { bodyOf, eyesOf, figureOf, MIDDLE, outline, POSES, type Body } from "./bots-figures";
import { makeLoop } from "./bots-loop";
import { ease, play as animate, still } from "./motion";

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
  /** How far one of its shut eyes is open. */
  peek: number;
  /** How far the mouth is open; shut, there is none. */
  mouth: number;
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
  peek: 0,
  mouth: 0,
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
  /** What it works on changed: a step forward. */
  nudge: [{ at: 0, by: { x: 1.4, wide: 0.07, tall: -0.05 } }, { at: 170 }],
  /** You let go of it. */
  hop: [
    { at: 0, by: { y: -2, wide: -0.06, tall: 0.09 } },
    { at: 125, by: { y: 0, wide: 0.05, tall: -0.07 } },
    { at: 215 },
  ],
  /** You let go of one that sleeps. */
  wobble: [
    { at: 0, by: { roll: -4, peek: 0.5 } },
    { at: 130, by: { roll: 3, peek: 0.5 } },
    { at: 260, by: { peek: 0.5 } },
    { at: 620 },
  ],
  /** Its result was read. */
  nod: [
    { at: 0, by: { y: 1.3, tall: -0.05, pitch: -13 } },
    { at: 95, by: {} },
    { at: 180, by: { y: 1.3, tall: -0.05, pitch: -13 } },
    { at: 275 },
  ],
  /** It is paused, and falls asleep. */
  yawn: [
    { at: 0, by: { tall: 0.13, wide: -0.05, pitch: 15, roll: -7, mouth: 0.6 } },
    { at: 150, by: { tall: 0.19, wide: -0.06, pitch: 19, roll: -7, mouth: 1 } },
    { at: 430, by: { y: 1.3, tall: -0.05, mouth: 0.25 } },
    { at: 700 },
  ],
  /** A session was dropped on it: it opens up and swallows. */
  catch: [
    { at: 0, by: { tall: 0.2, wide: 0.08, y: -2, big: 0.3, mouth: 1 } },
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

/** What a figure at rest does when its turn comes; `chance` is from 0 to 1. */
export function restingMove(status: BotStatus, asleep: boolean, chance: number): Move {
  if (status === "asks" || status === "failed") return "blink";
  if (asleep || status === "paused") return "breathe";
  if (status === "unread") return chance < 0.7 ? "tilt" : "stretch";
  const moves = ["blink", "blink", "blinkTwice", "lookLeft", "lookUp", "tilt", "stretch"] as const;
  return moves[Math.min(moves.length - 1, Math.floor(chance * moves.length))]!;
}

/** How long those that wait for the user wait before one of them asks again. */
const ASKS_EVERY = 20_000;

/** Whose turn it is among the figures at rest, and what it does. `asked` ms ago one last asked. */
export function turnOf<Who extends { status: BotStatus; asleep: boolean }>(
  resting: readonly Who[],
  asked: number,
  chance = Math.random,
): { who: Who; move: Move } | null {
  const asking = asked < ASKS_EVERY ? [] : resting.filter(({ status }) => status === "asks");
  const from = asking.length ? asking : resting;
  const who = from[Math.floor(chance() * from.length)];
  if (!who) return null;
  return { who, move: asking.length ? "ask" : restingMove(who.status, who.asleep, chance()) };
}

/** Without a pointer or a key for this long nobody looks: the figures move four times more rarely. */
const LEFT_ALONE = 30_000;

/** The time to the next move of a figure at rest; `chance` is from 0 to 1. */
export const restFor = (sinceInput: number, chance: number) =>
  (900 + chance * 1600) * (sinceInput < LEFT_ALONE ? 1 : 4);

/** What a figure does as its bot goes from one status to another. */
export function changeMove(from: BotStatus, to: BotStatus): Move | null {
  if (from === to) return null;
  if (to === "working") return "launch";
  if (to === "failed") return "shake";
  if (to === "asks") return "ask";
  if (to === "unread") return "cheer";
  if (to === "paused") return "yawn";
  // Else it woke up, or its question was answered.
  return from === "unread" ? "nod" : "wake";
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
  peek: [700, 1],
  mouth: [520, 0.8],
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
  const rad = Math.PI / 180;
  const ball = BALL + (SMALL_BALL - BALL) * flies;
  const mouth = Math.max(0, pose.mouth);
  return {
    body: outline(look.rays),
    turn: `rotate(${pose.turn.toFixed(2)} 12 12)`,
    // Squashed on its feet, leaned about its middle.
    figure: `translate(${pose.x.toFixed(3)} ${y.toFixed(3)}) rotate(${roll.toFixed(2)} 12 14) translate(12 22) scale(${pose.wide.toFixed(3)} ${pose.tall.toFixed(3)}) translate(-12 -22)`,
    // Under the eyes, on the same ball.
    mouth: {
      cx: (MIDDLE + pose.over + ball * Math.sin(yaw * rad) * Math.cos(pose.pitch * rad)).toFixed(2),
      cy: (pose.eyes + 5 - ball * Math.sin(pose.pitch * rad)).toFixed(2),
      rx: (1.7 * mouth * Math.max(0, Math.cos(yaw * rad))).toFixed(2),
      ry: (2.2 * mouth).toFixed(2),
    },
    eyes: [-1, 1].map((side) => {
      const peeks = eyes === "shut" && side === 1 && pose.peek > 0.05;
      const [path, width] = EYES[peeks ? "open" : eyes];
      const angle = (yaw + side * EYE_ANGLE) * rad;
      const facing = Math.cos(angle);
      const x = MIDDLE + pose.over + ball * Math.sin(angle) * Math.cos(pose.pitch * rad);
      const at = pose.eyes - ball * Math.sin(pose.pitch * rad);
      const lean = eyes === "sad" ? side * 24 : 0;
      const lid = Math.max(0.12, Math.min(1.15, peeks ? pose.peek : pose.lid));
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
  /** On the screen. */
  seen = true;
  /** No move is on and its springs are at rest; a bot that works goes on by its clock. */
  rests = true;
  private look: Look;
  private springs = Object.fromEntries(KEYS.map((key) => [key, { at: 0, speed: 0 }])) as Record<keyof Pose, Spring>;
  private from: Body;
  private mix: Spring = { at: 1, speed: 0 };
  private eyes: Eyes;
  private keys: { at: number; by: Partial<Pose> }[] = [];
  private by: Partial<Pose> = {};
  private move: Move | null = null;
  /** What is held for as long as a button is down on it, or something is carried over it. */
  private held: Partial<Pose> | null = null;
  private nudged = -Infinity;
  /** Where the pointer has the eyes, over where the pose has them. */
  private gaze: { yaw: number; pitch: number } | null = null;
  private turns = 0;
  /** Seconds of work, from a start of its own, so that no two bots move as one. */
  private clock = Math.random() * 5;
  private time = 0;
  private drawn: Frame | undefined;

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
    [this.keys, this.by, this.held, this.gaze, this.turns, this.rests] = [[], {}, null, null, 0, true];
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
    if (still() || !this.seen) return this.settle();
    this.start();
    if (move === "ask") asked = performance.now();
    if (move === "cheer") celebrate(this);
    if (move) this.play(move);
  }

  /** `after` ms from now; a launch waits for the end of a catch. */
  play(move: Move, after = 0) {
    this.start();
    const keys: readonly Key[] = MOVES[move];
    const swallows = move === "launch" && this.move === "catch" ? this.keys : [];
    const from = swallows.at(-1)?.at ?? this.time + after;
    this.keys = [...swallows, ...keys.map(({ at, by = {} }) => ({ at: from + at, by }))];
    for (const { turns = 0 } of keys) this.turns += turns;
    if (!swallows.length) this.by = {};
    this.move = move;
  }

  /** At most once in 4 s: the text of a bot at work can change with every step it takes. */
  nudge() {
    if (this.status !== "working" || performance.now() - this.nudged < 4000) return;
    this.nudged = performance.now();
    this.play("nudge");
  }

  /** Flat under the pointer with narrow eyes, or half awake. */
  press() {
    this.hold(this.sleeps ? { roll: 4, peek: 0.5 } : { wide: 0.06, tall: -0.1, lid: -0.45 });
  }
  release(landed: boolean) {
    this.hold(null);
    if (landed) this.play(this.sleeps ? "wobble" : "hop");
  }
  /** Something is held over it that it may have. */
  offer(on: boolean) {
    this.hold(on ? { y: -0.8, tall: 0.06, big: 0.2, mouth: 0.8 } : null);
  }
  private hold(pose: Partial<Pose> | null) {
    if (!pose && !this.held) return;
    this.held = pose;
    this.start();
  }

  get sleeps() {
    return this.asleep || this.status === "paused";
  }

  start() {
    if (still()) return;
    this.rests = false;
    loop.wake(this);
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
      this.gaze = null;
      this.start();
      return;
    }
    const box = this.svg.getBoundingClientRect();
    const [dx, dy] = [point.x - box.x - box.width / 2, point.y - box.y - box.height / 2];
    // Turned further the farther the pointer is, up to where both eyes still show.
    const bend = (length: number, most: number) => (most * length) / (Math.abs(length) + 60);
    this.gaze = { yaw: bend(dx, 52), pitch: bend(-dy, 30) };
    this.start();
  }

  private rays(): Body {
    if (this.mix.at === 1) return this.look.body;
    return this.look.body.map((ray, index) => {
      const from = this.from[index]!;
      return Math.max(1, from + (ray - from) * this.mix.at);
    });
  }

  pass(ms: number) {
    this.time += ms;
  }

  /** Moves on by `ms`; answers when it needs the next frame, for the loop. */
  step(ms: number) {
    if (still()) {
      this.settle();
      return Infinity;
    }
    this.time += ms;
    while (this.keys.length && this.keys[0]!.at <= this.time) this.by = this.keys.shift()!.by;
    // Other eyes come in behind a blink.
    if (this.eyes !== this.look.eyes && this.springs.lid.at < 0.25) this.eyes = this.look.eyes;
    let rests = true;
    const spring = (state: Spring, key: keyof typeof SPRINGS, goal: number, enough: number) => {
      const [own, rest] = SPRINGS[key];
      // A press is answered at once.
      const stiff = this.held ? own * 3 : own;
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
      let goal = this.look.pose[key] + (this.by[key] ?? 0) + (this.held?.[key] ?? 0);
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
    this.rests = rests && !this.keys.length;
    this.draw();
    if (!rests) return 0;
    // Work alone is drawn at half the rate.
    if (this.status === "working" && this.seen) return 30;
    return this.keys.length ? Math.max(0, this.keys[0]!.at - this.time) : Infinity;
  }

  private draw() {
    const pose = Object.fromEntries(KEYS.map((key) => [key, this.springs[key].at])) as Pose;
    const frame = drawing({ rays: this.rays(), eyes: this.eyes, pose }, this.clock);
    paint(this.svg, frame, this.drawn);
    this.drawn = frame;
  }
}

type Frame = ReturnType<typeof drawing>;

/** Writes a frame on the elements `Figure` made; `drawn` is the one before it. */
function paint(svg: SVGSVGElement, frame: Frame, drawn: Frame | undefined) {
  const figure = svg.lastElementChild!;
  const [bars, body, mouth, ...eyes] = figure.children;
  figure.setAttribute("transform", frame.figure);
  if (frame.turn !== drawn?.turn) {
    bars!.setAttribute("transform", frame.turn);
    body!.setAttribute("transform", frame.turn);
  }
  if (frame.body !== drawn?.body) body!.setAttribute("d", frame.body);
  if (frame.mouth.ry !== "0.00" || drawn?.mouth.ry !== "0.00")
    for (const [name, value] of Object.entries(frame.mouth)) mouth!.setAttribute(name, value);
  for (const [index, { y, opacity }] of frame.bars.entries()) {
    if (opacity === "0.000" && drawn?.bars[index]!.opacity === opacity) continue;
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

const actors = new Map<Element, Actor>();
const loop = makeLoop();

// ---- At rest --------------------------------------------------------------------------------------------------------

/** When a bot last asked for the user, and when the user last did something. */
let asked = 0;
let input = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

const away = () => document.hidden || document.documentElement.hasAttribute("data-inactive");

function rest() {
  clearTimeout(timer);
  timer = setTimeout(
    () => {
      rest();
      if (away() || still()) return;
      // Reduced motion stopped them, and it is off again.
      for (const actor of actors.values()) if (actor.seen && actor.status === "working" && actor.rests) actor.start();
      const now = performance.now();
      const resting = [...actors.values()].filter(
        (actor) => actor.seen && actor.rests && !actor.led && actor.status !== "working",
      );
      const turn = turnOf(resting, now - asked);
      if (turn?.move === "ask") asked = now;
      turn?.who.play(turn.move);
    },
    restFor(away() ? Infinity : performance.now() - input, Math.random()),
  );
}

function onInput() {
  const before = input;
  input = performance.now();
  if (input - before >= LEFT_ALONE) rest();
}

const onSight = (entries: IntersectionObserverEntry[]) => {
  for (const { target, isIntersecting } of entries) {
    const actor = actors.get(target);
    if (!actor || actor.seen === isIntersecting) continue;
    actor.seen = isIntersecting;
    if (isIntersecting && actor.status === "working") actor.start();
  }
};
let sight: IntersectionObserver | undefined;

let greeted = false;
/** The first time the list shows, those in sight wake one after the other. */
export function greet() {
  if (greeted) return;
  greeted = true;
  const awake = [...actors.values()].filter((actor) => actor.seen && actor.rests && !actor.sleeps);
  for (const [index, actor] of awake.slice(0, 8).entries()) actor.play("wake", index * 40);
}

// ---- The pointer and the keys ---------------------------------------------------------------------------------------

/** How near the pointer comes before a figure looks at it. */
const NEAR = 170;
let moved = 0;
let idle: ReturnType<typeof setTimeout> | undefined;
let under: Element | null = null;
const leave = () => {
  for (const actor of actors.values()) actor.follow(null);
};
/** Eyes on something go home when nothing moved it for a while. */
const lookAwayLater = () => {
  clearTimeout(idle);
  idle = setTimeout(leave, 2500);
};
const farFrom = ({ svg }: Actor, x: number, y: number) => {
  const box = svg.getBoundingClientRect();
  return Math.hypot(x - box.x - box.width / 2, y - box.y - box.height / 2);
};
function onPointer(event: MouseEvent) {
  onInput();
  if (still() || event.timeStamp - moved < 30) return;
  moved = event.timeStamp;
  lookAwayLater();
  const over = event.target instanceof Element ? event.target.closest("button") : null;
  for (const actor of actors.values()) {
    if (!actor.seen) continue;
    const near = farFrom(actor, event.clientX, event.clientY) < NEAR;
    actor.follow(near ? { x: event.clientX, y: event.clientY } : null);
    if (over && over !== under && over.contains(actor.svg) && actor.rests) actor.play("perk");
  }
  under = over;
}

const inside = (where: Element) => [...actors.values()].filter((actor) => actor.seen && where.contains(actor.svg));

/** A face, or the button it stands in, goes down with the pointer and springs up as it is let go. */
function onPress(event: PointerEvent) {
  onInput();
  const on = event.target instanceof Element && (event.target.closest("button") ?? event.target.closest("[data-does]"));
  // The Mac's Control-click opens a menu and may never be let go.
  if (!on || event.button !== 0 || event.ctrlKey || still()) return;
  const pressed = inside(on);
  if (!pressed.length) return;
  for (const actor of pressed) actor.press();
  const over = new AbortController();
  const release = (last: Event) => {
    over.abort();
    const landed = last.type === "pointerup" && last.target instanceof Node && on.contains(last.target);
    for (const actor of pressed) actor.release(landed);
    if (landed) land(pressed[0]!.avatar, "hop");
  };
  const options = { capture: true, signal: over.signal };
  for (const end of ["pointerup", "pointercancel", "dragstart"]) document.addEventListener(end, release, options);
  window.addEventListener("blur", release, options);
}

/** Pressed by a key, it hops too. */
function onClick(event: MouseEvent) {
  const on = event.detail === 0 && event.target instanceof Element && event.target.closest("button");
  const pressed = on && !still() ? inside(on) : [];
  for (const actor of pressed) actor.release(true);
  if (pressed.length) land(pressed[0]!.avatar, "hop");
}

/** Lands in a figure that appears in a moment: a click on a face opens the page with the same face at its head. */
let expected: { avatar: number; move: Move; until: number } | undefined;
export function land(avatar: number, move: Move) {
  expected = { avatar, move, until: performance.now() + 1000 };
}

let attended = 0;
/** The faces in `where` read along while the user types to them. */
export function attend(where: Element | null | undefined, field: HTMLInputElement | HTMLTextAreaElement) {
  const now = performance.now();
  if (!where || still() || now - attended < 300) return;
  attended = now;
  lookAwayLater();
  const box = field.getBoundingClientRect();
  const typed = field.value.length - field.value.lastIndexOf("\n") - 1;
  // About where the caret is, by letters of 6.5 px.
  const point = { x: box.x + Math.min(box.width, 10 + typed * 6.5), y: box.y + Math.min(box.height, 30) };
  for (const actor of inside(where)) actor.follow(point);
}

// ---- Answers --------------------------------------------------------------------------------------------------------

/** Has the living figures inside `where` make a move, as an answer to something the user did. */
export function react(where: Element | null | undefined, move: Move) {
  if (!where || still()) return;
  for (const actor of inside(where)) actor.play(move);
}

/** What the bots in `where` work on changed. */
export function nudge(where: Element) {
  if (!still()) for (const actor of inside(where)) actor.nudge();
}

/** A ring in its color, and a look from the two next to it. */
function celebrate(actor: Actor) {
  animate(
    actor.svg.firstElementChild!,
    [
      { opacity: 0, transform: "scale(0.7)" },
      { opacity: 0.55, transform: "scale(0.75)", offset: 0.07 },
      { opacity: 0, transform: "scale(1.45)" },
    ],
    // As it takes off.
    { duration: 520, ease: ease.enter, delay: 160 },
  );
  const box = actor.svg.getBoundingClientRect();
  const at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const near = [...actors.values()]
    .filter((other) => other !== actor && other.seen && !other.led)
    .map((other) => ({ other, far: farFrom(other, at.x, at.y) }))
    .filter(({ far }) => far > 0 && far < NEAR)
    .sort((a, b) => a.far - b.far)
    .slice(0, 2);
  for (const { other } of near) other.follow(at);
  if (near.length) setTimeout(() => near.forEach(({ other }) => other.follow(null)), 500);
}

// ---- On the page ----------------------------------------------------------------------------------------------------

/** Has the figure live as its bot does, until `drop`. */
export function enliven(svg: SVGSVGElement, avatar: number, status: BotStatus, asleep: boolean) {
  const actor = new Actor(svg, avatar, status, asleep);
  if (!actors.size) begin();
  actors.set(svg, actor);
  sight!.observe(svg);
  if (status === "working") actor.start();
  if (expected?.avatar === avatar && performance.now() < expected.until && !still()) {
    actor.play(actor.sleeps && expected.move === "hop" ? "wobble" : expected.move);
    expected = undefined;
  }
  return {
    become: (...now: [avatar: number, status: BotStatus, asleep: boolean]) => actor.become(...now),
    offer: (on: boolean) => actor.offer(on),
    drop: () => {
      actors.delete(svg);
      sight?.unobserve(svg);
      loop.drop(actor);
      if (!actors.size) end();
    },
  };
}

function begin() {
  asked = input = performance.now();
  sight = new IntersectionObserver(onSight);
  rest();
  document.addEventListener("pointermove", onPointer, { passive: true });
  // A drag sends no pointer events: the figures watch what is carried past them all the same.
  document.addEventListener("dragover", onPointer, { passive: true });
  document.addEventListener("pointerdown", onPress, true);
  document.addEventListener("click", onClick, true);
  document.addEventListener("keydown", onInput, true);
}

function end() {
  sight?.disconnect();
  clearTimeout(timer);
  clearTimeout(idle);
  document.removeEventListener("pointermove", onPointer);
  document.removeEventListener("dragover", onPointer);
  document.removeEventListener("pointerdown", onPress, true);
  document.removeEventListener("click", onClick, true);
  document.removeEventListener("keydown", onInput, true);
}
