import { expect, test } from "vitest";
import { bottomLimits, clampWidth, initialSession, lastProject, rememberSession } from "./navigation";

test("an empty window starts in the project used last", () => {
  const projects = [{ path: "/a" }, { path: "/b" }];
  expect(lastProject(projects, [{ project: "/gone" }, { project: "/b" }, { project: "/a" }])).toBe("/b");
  expect(lastProject(projects, [])).toBe("/a");
  expect(lastProject([], [{ project: "/b" }])).toBeUndefined();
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

test("the sidebar leaves the panes 640 px and keeps its foot in one line", () => {
  expect(clampWidth(100, 1440)).toBe(276);
  expect(clampWidth(2000, 1440)).toBe(800);
  expect(clampWidth(500, 700)).toBe(276);
});

test("the dock below leaves the conversation room in a low window", () => {
  const limits = [780, 360, 1000, 240].map((viewport) => bottomLimits(viewport, viewport - 52));
  expect(limits).toEqual([
    [180, 568],
    [148, 148],
    [180, 750],
    [28, 28],
  ]);
});
