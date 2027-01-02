import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, test, vi } from "vitest";
import { ease, fadesToContent, ms, play, still } from "./motion";

const own = readFileSync(new URL("motion.css", import.meta.url), "utf8");
const kit = readFileSync(createRequire(import.meta.url).resolve("@rokartur/ui/styles.css"), "utf8");
const values = (css: string, name: string) =>
  [...css.matchAll(new RegExp(`--${name}: ([^;]+);`, "g"))].map((found) => found[1]);

test.each(Object.entries(ms))("--duration-%s is %i ms in the style sheets too", (name, value) => {
  expect(values(kit + own, `duration-${name}`)).toEqual([`${value}ms`]);
});

test.each(Object.entries(ease).filter(([name]) => name !== "spring"))("--ease-%s is one curve", (name, curve) => {
  expect(values(kit + own, `ease-${name}`)).toEqual([curve]);
});

// Node has no CSS.supports, as a web view before linear(): both have the fallback.
test("the spring's fallback is the one of the style sheet", () => {
  expect(values(own, "ease-spring")).toEqual([ease.spring]);
});

test("the spring is the kit's", () => {
  const source = readFileSync(new URL("motion.ts", import.meta.url), "utf8");
  expect(source).toContain(`"${values(kit, "ease-spring")[0]}"`);
});

test("nothing plays under reduced motion", () => {
  const dataset: Record<string, string> = {};
  vi.stubGlobal("document", { documentElement: { dataset } });
  const played: unknown[] = [];
  const element = { animate: (...call: unknown[]) => played.push(call) } as unknown as Element;
  play(element, [], { duration: ms.fast, ease: ease.enter });
  expect([still(), played.length]).toEqual([false, 1]);
  dataset.reducedMotion = "true";
  play(element, [], { duration: ms.fast, ease: ease.enter });
  expect([still(), played.length]).toEqual([true, 1]);
});

test("only what takes a skeleton's place fades in", async () => {
  vi.stubGlobal("document", { documentElement: { dataset: {} } });
  const played: string[] = [];
  const child = (name: string) => ({ animate: () => played.push(name) });
  const parent = { children: [child("tabs"), child("skeleton")] };
  const leave = fadesToContent({ parentElement: parent } as unknown as Element)!;
  leave();
  parent.children = [parent.children[0]!, child("notice"), child("rows")];
  await Promise.resolve();
  expect(played).toEqual(["notice", "rows"]);
});
