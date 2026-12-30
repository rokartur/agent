import { expect, test } from "vitest";
import { initialSession, rememberSession } from "./navigation";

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
