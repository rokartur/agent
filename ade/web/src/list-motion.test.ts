import { expect, test } from "vitest";
import { planMotion, type Move, type Place, type Pose } from "./list-motion";

/** Rows of 50 px under each other. The page holds those from place `drawn[0]` up to `drawn[1]`. */
const list = (keys: string, drawn: [number, number] = [0, Infinity]): Place[] =>
  [...keys].map((key, index) => ({
    key,
    start: index * 50,
    size: 50,
    drawn: index >= drawn[0] && index < drawn[1],
  }));
const letters = (from: number, count: number) =>
  String.fromCodePoint(...Array.from({ length: count }, (_, index) => 0x4e00 + from + index));
const view = { top: 0, bottom: 600, shift: 0 };
const pose = (y: number, opacity = 1): Pose => ({ y, opacity });
const home = (kind: Move["kind"], key: string, from: Pose): Move => ({ key, kind, from, to: pose(0) });
const fades = (key: string, y = 0): Move => ({ key, kind: "go", from: pose(y), to: pose(y, 0) });

test("a list that stays plays nothing", () => {
  expect(planMotion(list("abc"), list("abc"), view)).toEqual([]);
});

test("a row that leaves fades where it was, and those under it close the gap", () => {
  expect(planMotion(list("abcd"), list("acd"), view)).toEqual([
    fades("b"),
    home("move", "c", pose(50)),
    home("move", "d", pose(50)),
  ]);
});

test("the only row fades too", () => {
  expect(planMotion(list("a"), [], view)).toEqual([fades("a")]);
});

test("a new row comes from above, at most 24 px, and pushes those under it", () => {
  expect(planMotion(list("ab"), list("axb"), view)).toEqual([
    home("come", "x", pose(-24, 0)),
    home("move", "b", pose(-50)),
  ]);
});

test("rows far out of sight stay still", () => {
  const keys = letters(0, 100);
  // The new one, and those that lay within the 600 px of the view or the 100 px under it.
  expect(planMotion(list(keys), list(`x${keys}`), view)).toHaveLength(16);
});

test.each([
  ["rows pushed by less than the view glide together", 10, { kind: "move", from: pose(500), to: pose(0) }],
  ["rows pushed in from beyond the view come the last 400 px", 30, { kind: "come", from: pose(400, 0), to: pose(0) }],
])("%s", (_, size, expected) => {
  const [head, fold, rest] = [letters(0, 1), letters(1, size), letters(50, 60)];
  // The page holds the first 20 rows, of which the view shows 12.
  const plan = planMotion(list(head + fold + rest, [0, 20]), list(head + rest, [0, 20]), view)!;
  const gone = plan.filter(({ kind }) => kind === "go");
  expect(gone).toHaveLength(Math.min(size, 14));
  const pushed = plan.slice(gone.length);
  expect(pushed).toEqual([...rest].slice(0, pushed.length).map((key) => ({ key, ...expected })));
});

test("rows pushed out of the page glide out of it", () => {
  const plan = planMotion(list("abcdefgh", [0, 8]), list(`a${letters(0, 7)}bcdefgh`, [0, 8]), view)!;
  expect(plan.filter(({ kind }) => kind === "push").map(({ key, to }) => [key, to.y])).toEqual(
    [..."bcdefgh"].map((key) => [key, 350]),
  );
});

test("a row that jumps far fades out here and in there; its neighbors make room", () => {
  const plan = planMotion(list("abcdefghijk"), list("akbcdefghij"), view)!;
  expect(plan.slice(0, 2)).toEqual([fades("k"), home("come", "k", pose(0, 0))]);
  expect(plan.slice(2)).toEqual([..."bcdefghij"].map((key) => home("move", key, pose(-50))));
});

test("a change on the way goes on from where the rows are", () => {
  const poses = new Map([["c", pose(20)]]);
  expect(planMotion(list("acd"), list("abcd"), view, poses, new Map([["b", pose(0, 0.4)]]))).toEqual([
    home("come", "b", pose(-24 * 0.6, 0.4)),
    home("move", "c", pose(-30)),
    home("move", "d", pose(-50)),
  ]);
  expect(planMotion(list("acd"), list("ad"), view, poses)).toEqual([fades("c", 20), home("move", "d", pose(50))]);
});

test("a guessed size that becomes real moves only what is on its way", () => {
  const [before, after] = [list("abc"), list("abc")];
  before[0]!.drawn = false;
  after[0]!.size = 40;
  after[1]!.start = 40;
  after[2]!.start = 90;
  expect(planMotion(before, after, view)).toEqual([]);
  expect(planMotion(before, after, view, new Map([["c", pose(30)]]))).toEqual([home("move", "c", pose(40))]);
});

test("a row in the page that grows pushes those under it", () => {
  const after = list("abc");
  after[0]!.size = 80;
  after[1]!.start = 80;
  after[2]!.start = 130;
  expect(planMotion(list("abc"), after, view)).toEqual([home("move", "b", pose(-30)), home("move", "c", pose(-30))]);
});

test("what the scroll position went with the change is part of the way", () => {
  // The list got shorter at its end: the view is pulled up in it by a row, and the rows glide down with it.
  expect(planMotion(list("abcd"), list("abd"), { ...view, shift: -50 })).toEqual([
    fades("c", -50),
    home("move", "a", pose(-50)),
    home("move", "b", pose(-50)),
  ]);
  // The virtualizer held the view as a row above it grew: nothing moved on screen.
  const after = list("abc");
  after[0]!.size = 80;
  after[1]!.start = 80;
  after[2]!.start = 130;
  expect(planMotion(list("abc"), after, { top: 80, bottom: 680, shift: 30 })?.map(({ key }) => key)).toEqual(["a"]);
});

test("a list of which more than 40 rows in sight are others is shown at once", () => {
  expect(planMotion(list(letters(0, 25)), list(letters(100, 25)), { ...view, bottom: 1300 })).toBeNull();
});
