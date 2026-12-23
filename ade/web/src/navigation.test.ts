import { expect, test } from "vitest";
import {
  clampWidth,
  destination,
  initialSession,
  isScratch,
  rememberSession,
  sessionInFront,
  visit,
  type Visits,
} from "./navigation";

test("back skips a removed session, navigation trims forward history and duplicate clicks add nothing", () => {
  const trail: Visits = { path: [null, "one", "removed", "two", "three"], at: 3 };
  const known = new Set(["one", "two", "three"]);
  expect(destination(trail, -1, known)).toBe(1);
  expect(destination(trail, 1, known)).toBe(4);
  expect(destination({ ...trail, at: 1 }, -1, known)).toBe(0);
  expect(destination({ ...trail, at: 0 }, -1, known)).toBe(-1);
  expect(visit(trail, "two")).toBe(trail);
  expect(visit(trail, "four")).toEqual({ path: [null, "one", "removed", "two", "four"], at: 4 });
});

test("a stale width must leave room for the center pane", () => {
  expect(clampWidth(Number.NaN, 900)).toBe(256);
  expect(clampWidth(-1, 900)).toBe(256);
  expect(clampWidth(333.2, 1100)).toBe(333);
  expect(clampWidth(900, 800)).toBe(440);
});

test("the selected session wins over a newer terminal message after a restart", () => {
  const values = new Map<string, string>();
  const device = {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value);
    },
  };
  const main = { id: "main", command: [] };
  const source = { id: "source", command: ["agent", "serve"] };
  const side = { id: "side", side_parent: "source", command: [] };
  rememberSession(main, device);
  expect(initialSession([side, source, main], device)).toBe("main");
  expect(initialSession([side, source], device)).toBe("source");
  expect(initialSession([side], device)).toBe(null);
  rememberSession(side, device);
  expect(initialSession([side, source, main], device)).toBe("main");
  rememberSession({ ...source, id: "private", private: true }, device);
  rememberSession({ ...source, id: "first-contact", command: ["agent", "serve", "--no-session"] }, device);
  expect([...values.values()]).toEqual(["main"]);
  const broken = {
    getItem: () => {
      throw new Error("storage disabled");
    },
    setItem: () => {
      throw new Error("disk full");
    },
  };
  expect(initialSession([side, source, main], broken)).toBe("source");
  expect(() => rememberSession(source, broken)).not.toThrow();
});

test("a session not listed yet leaves the one before it in front; one that left the list gives way to the first", () => {
  const [other, before, made] = ["other", "before", "made"].map((id) => ({ id, command: [] }));
  expect(sessionInFront([other, before], "made", "before")).toBe(before);
  expect(sessionInFront([made, other, before], "made", "before")).toBe(made);
  expect(sessionInFront([other, before], "made", "made")).toBe(other);
  expect(sessionInFront([other], "made", "before")).toBe(other);
  expect(sessionInFront([other, { ...before, private: true }], "made", "before")).toMatchObject({ id: "before" });
  expect(sessionInFront([other, before], undefined, undefined)).toBe(other);
  expect(sessionInFront([other, before], null, "before")).toBeUndefined();
});

test("a promoted Scratch folder is a project on both desktop path formats", () => {
  for (const root of ["/home/test/.agents/app/scratch", String.raw`C:\Users\test\.agents\app\scratch`]) {
    const sep = root.includes("/") ? "/" : "\\";
    expect(isScratch({ project: root })).toBe(true);
    expect(isScratch({ project: root + sep })).toBe(true);
    expect(isScratch({ project: root + sep + "thread" })).toBe(false);
  }
});
