import { isDragRelease, rowForKey, rowForText } from "@rokartur/ui/context-menu";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { openLink } from "./ipc";
import { MotionGlobalConfig, useReducedMotion } from "motion/react";
import { createElement } from "react";
import { renderToString } from "react-dom/server";
import { clearSearch, isOver, isProse, openOutside, pinchDelta, pressDefaultButton, setReducedMotion } from "./native";

vi.mock("./ipc", () => ({ openLink: vi.fn(async () => {}), pressTitleTwice: vi.fn() }));

class Fake {
  constructor(readonly fits: string[] = []) {}
  matches(selector: string) {
    return this.fits.some((each) => selector.includes(each));
  }
  inside: { querySelectorAll: () => unknown[] } | null = null;
  closest(selector: string) {
    return selector.includes("dialog") ? this.inside : this.matches(selector) ? this : null;
  }
}
class Field extends Fake {
  type = "search";
  value = "";
  readOnly = false;
  select = vi.fn();
}

beforeEach(() => {
  vi.stubGlobal("Element", Fake);
  vi.stubGlobal("HTMLInputElement", Field);
});
afterEach(() => vi.unstubAllGlobals());

const key = (name: string, target: unknown) => {
  const event = Object.assign(new Event("keydown", { cancelable: true }), { key: name });
  Object.defineProperty(event, "target", { value: target });
  return event as unknown as KeyboardEvent;
};

test("Return presses the one filled button of a dialog", () => {
  const click = vi.fn();
  const target = new Fake(["button"]);
  target.inside = { querySelectorAll: () => [{ click }] };
  pressDefaultButton(key("Enter", target));
  expect(click).toHaveBeenCalledTimes(1);

  target.inside = { querySelectorAll: () => [{ click }, { click }] };
  pressDefaultButton(key("Enter", target));
  expect(click).toHaveBeenCalledTimes(1);
});

test("Return in a key name field does not run the bulk action in a dialog without a default", () => {
  const click = vi.fn();
  const field = new Field(["[data-no-default]"]);
  field.inside = { querySelectorAll: () => [{ click }] };
  pressDefaultButton(key("Enter", field));
  expect(click).not.toHaveBeenCalled();
});

test("Return stays with a button reached by the keyboard and with a text area", () => {
  const click = vi.fn();
  for (const target of [new Fake(["button", ":focus-visible"]), new Fake(["textarea"])]) {
    target.inside = { querySelectorAll: () => [{ click }] };
    pressDefaultButton(key("Enter", target));
  }
  expect(click).not.toHaveBeenCalled();
});

test("Escape empties a search field and only then goes on", () => {
  const execCommand = vi.fn();
  vi.stubGlobal("document", { execCommand });
  const field = new Field();
  field.value = "abc";
  const first = key("Escape", field);
  clearSearch(first);
  expect(execCommand).toHaveBeenCalledWith("delete");
  expect(first.defaultPrevented).toBe(true);
  field.value = "";
  const second = key("Escape", field);
  clearSearch(second);
  expect(second.defaultPrevented).toBe(false);
});

test("only what is written for people is checked for spelling", () => {
  const field = (tagName: string, spellcheck: boolean, attribute: string | null) => ({
    tagName,
    spellcheck,
    getAttribute: () => attribute,
  });
  expect(isProse(field("INPUT", true, null))).toBe(false);
  expect(isProse(field("INPUT", true, "true"))).toBe(true);
  expect(isProse(field("TEXTAREA", true, null))).toBe(true);
  expect(isProse(field("TEXTAREA", false, "false"))).toBe(false);
});

test("a point is on a selection when one of its lines is under it", () => {
  const lines = [
    { left: 10, right: 50, top: 0, bottom: 10 },
    { left: 0, right: 20, top: 10, bottom: 20 },
  ];
  expect(isOver(lines, 40, 5)).toBe(true);
  expect(isOver(lines, 40, 15)).toBe(false);
});

test("a pinch out and back in comes to no turn of the wheel", () => {
  expect(pinchDelta(2)).toBeLessThan(0);
  expect(pinchDelta(2) + pinchDelta(0.5)).toBeCloseTo(0);
});

test("a context menu stops at its ends and finds rows by their letters", () => {
  expect(rowForKey("ArrowDown", -1, 3)).toBe(0);
  expect(rowForKey("ArrowDown", 2, 3)).toBe(2);
  expect(rowForKey("ArrowUp", 0, 3)).toBe(0);
  expect(rowForKey("ArrowUp", -1, 3)).toBe(2);
  expect(rowForKey("PageDown", 0, 3)).toBe(2);
  const labels = ["Rename", "Remove", "Copy"];
  expect(rowForText("r", 0, labels)).toBe(1);
  expect(rowForText("re", 1, labels)).toBe(1);
  expect(rowForText("ren", 1, labels)).toBe(0);
  expect(rowForText("x", 0, labels)).toBeUndefined();
});

test("a held press picks the row it ends on, a quick click leaves the menu open", () => {
  const up = (button: number, clientX: number) => ({ button, clientX, clientY: 0 }) as PointerEvent;
  expect(isDragRelease({ x: 0, y: 0 }, up(2, 30))).toBe(true);
  expect(isDragRelease({ x: 0, y: 0 }, up(2, 2))).toBe(false);
  expect(isDragRelease({ x: 0, y: 0 }, up(0, 30))).toBe(false);
  expect(isDragRelease({ x: 0, y: 0 }, up(1, 30))).toBe(false);
});

test("a link nobody took opens outside, and an anchor of the page stays", () => {
  const press = (href: string) => {
    const event = new Event("click", { cancelable: true });
    Object.defineProperty(event, "target", {
      value: Object.assign(new Fake(), { closest: () => ({ getAttribute: () => href }) }),
    });
    openOutside(event as MouseEvent);
    return event.defaultPrevented;
  };
  expect(press("https://example.com/a")).toBe(true);
  expect(openLink).toHaveBeenCalledWith("", "https://example.com/a");
  expect(press("#part")).toBe(false);
  expect(openLink).toHaveBeenCalledTimes(1);
});

test("typed letters find a row whose name has marks", () => {
  expect(rowForText("z", -1, ["Alpha", "Żółty"])).toBe(1);
  expect(rowForText("lod", -1, ["Alpha", "Łódź"])).toBe(1);
  expect(rowForText("ż", -1, ["Alpha", "Zebra"])).toBe(1);
});

test("the motion library follows the app's setting, not the system's", () => {
  const Reads = () => createElement("i", null, String(useReducedMotion()));
  setReducedMotion(true);
  expect(renderToString(createElement(Reads))).toBe("<i>true</i>");
  expect(MotionGlobalConfig.skipAnimations).toBe(true);
  setReducedMotion(false);
  expect(renderToString(createElement(Reads))).toBe("<i>false</i>");
  expect(MotionGlobalConfig.skipAnimations).toBe(false);
});
