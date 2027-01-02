import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BotStatus } from "./bots-model";
import { changeMove, enliven, MOVES, restFor, turnOf } from "./bots-motion";

const who = (status: BotStatus, asleep = false) => ({ status, asleep });
const always = (value: number) => () => value;

test("one that waits for the user asks again after 20 seconds, and only blinks before", () => {
  const asks = who("asks");
  const resting = [who("idle"), asks, who("idle")];
  expect(turnOf(resting, 20_000, always(0))).toEqual({ who: asks, move: "ask" });
  expect(turnOf([asks], 19_999, always(0))).toEqual({ who: asks, move: "blink" });
});

test("with nobody waiting any figure can have the turn, and a sleeping one only breathes", () => {
  expect(turnOf([who("idle"), who("unread")], 60_000, always(0.6))!.who.status).toBe("unread");
  expect(turnOf([who("paused", true)], 60_000, always(0.6))!.move).toBe("breathe");
  expect(turnOf([], 60_000, always(0))).toBeNull();
});

test("after 30 seconds without the user the moves come four times more rarely", () => {
  expect(restFor(29_999, 0.5)).toBe(1700);
  expect(restFor(30_000, 0.5)).toBe(6800);
});

test("a result that was read is nodded at, a pause is yawned at, and an answer wakes", () => {
  expect([changeMove("unread", "idle"), changeMove("working", "paused"), changeMove("asks", "idle")]).toEqual([
    "nod",
    "yawn",
    "wake",
  ]);
  expect(changeMove("idle", "idle")).toBeNull();
});

test("the last key of every move goes home", () => {
  for (const keys of Object.values(MOVES)) expect(keys.at(-1)).toEqual({ at: expect.any(Number) });
});

/** What a figure is drawn on, as `Figure` makes it, and what the module reads of the page. */
const part = (...children: unknown[]) => ({
  children,
  attributes: {} as Record<string, string>,
  setAttribute(name: string, value: string) {
    this.attributes[name] = value;
  },
});
function svg() {
  const figure = part(part(part(), part(), part()), part(), part(), part(), part());
  return {
    figure,
    svg: { firstElementChild: part(), lastElementChild: figure } as unknown as SVGSVGElement,
  };
}

let frames = 0;
let inactive = false;
beforeEach(() => {
  [frames, inactive] = [0, false];
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
  vi.stubGlobal("requestAnimationFrame", (run: (now: number) => void) => {
    frames++;
    return setTimeout(() => run(performance.now()), 16) as unknown as number;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => clearTimeout(id));
  vi.stubGlobal("document", {
    documentElement: { dataset: {}, hasAttribute: () => inactive },
    addEventListener: () => {},
    removeEventListener: () => {},
  });
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test("a window left alone draws only the moves, and none without the focus", () => {
  const figures = [1, 2, 3].map((avatar) => enliven(svg().svg, avatar, "idle", false));
  vi.advanceTimersByTime(30_000);
  frames = 0;
  vi.advanceTimersByTime(60_000);
  // Of 3750 there are; one look is half a second of them.
  expect(frames).toBeGreaterThan(20);
  expect(frames).toBeLessThan(900);
  inactive = true;
  vi.advanceTimersByTime(12_000);
  frames = 0;
  vi.advanceTimersByTime(60_000);
  expect(frames).toBe(0);
  figures.forEach((figure) => figure.drop());
  expect(vi.getTimerCount()).toBe(0);
});

test("one that works is drawn at half the rate, also without the focus", () => {
  inactive = true;
  const { svg: drawn, figure } = svg();
  const works = enliven(drawn, 1, "working", false);
  const setAttribute = vi.spyOn(figure, "setAttribute");
  vi.advanceTimersByTime(3000);
  setAttribute.mockClear();
  vi.advanceTimersByTime(1000);
  expect(setAttribute.mock.calls.length).toBeGreaterThan(25);
  expect(setAttribute.mock.calls.length).toBeLessThan(35);
  works.drop();
});

test("its mouth is open for what is held over it, and shut once it works", () => {
  const { svg: drawn, figure } = svg();
  const mouth = figure.children[2] as ReturnType<typeof part>;
  const bot = enliven(drawn, 1, "idle", false);
  bot.offer(true);
  vi.advanceTimersByTime(500);
  expect(Number(mouth.attributes.ry)).toBeGreaterThan(1);
  bot.offer(false);
  bot.become(1, "working", false);
  vi.advanceTimersByTime(2000);
  expect(mouth.attributes.ry).toBe("0.00");
  expect(figure.children[0]).toMatchObject({ attributes: { transform: "rotate(90.00 12 12)" } });
  bot.drop();
});
