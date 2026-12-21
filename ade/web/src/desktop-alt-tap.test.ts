import { describe, expect, test, vi } from "vitest";
import { makeAltMenuTap, watchAltMenuTap, type AltKeyInput } from "./desktop-alt-tap";

const key = (type: AltKeyInput["type"], code: string, more: Partial<AltKeyInput> = {}): AltKeyInput => ({
  type,
  code,
  key: code.startsWith("Alt") ? "Alt" : code.replace("Key", "").toLowerCase(),
  control: false,
  shift: false,
  meta: false,
  isAutoRepeat: false,
  ...more,
});

describe("a lone Alt tap", () => {
  test("opens the menu on release", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "AltLeft"));
    expect(open).not.toHaveBeenCalled();
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).toHaveBeenCalledTimes(1);
    // The right Alt taps too, and each tap opens once.
    tap.onKey(key("keyDown", "AltRight"));
    tap.onKey(key("keyUp", "AltRight"));
    expect(open).toHaveBeenCalledTimes(2);
  });

  test("held down still opens once, on release", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "AltLeft"));
    tap.onKey(key("keyDown", "AltLeft", { isAutoRepeat: true }));
    tap.onKey(key("keyDown", "AltLeft", { isAutoRepeat: true }));
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).toHaveBeenCalledTimes(1);
  });
});

describe("Alt with anything else", () => {
  test("a key pressed during the hold makes it a chord", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "AltLeft"));
    tap.onKey(key("keyDown", "KeyF"));
    tap.onKey(key("keyUp", "KeyF"));
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).not.toHaveBeenCalled();
  });

  test("a key or modifier already down makes it a chord", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "KeyB"));
    tap.onKey(key("keyDown", "AltLeft"));
    tap.onKey(key("keyUp", "AltLeft"));
    tap.onKey(key("keyUp", "KeyB"));
    for (const modifier of ["control", "shift", "meta"] as const) {
      tap.onKey(key("keyDown", "AltLeft", { [modifier]: true }));
      tap.onKey(key("keyUp", "AltLeft"));
    }
    expect(open).not.toHaveBeenCalled();
  });

  test("a held key first seen as a repeat, as after the window regains focus, disarms", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "AltLeft"));
    tap.onKey(key("keyDown", "KeyJ", { isAutoRepeat: true }));
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).not.toHaveBeenCalled();
  });

  test("a click or a wheel turn during the hold disarms", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "AltLeft"));
    tap.disarm();
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).not.toHaveBeenCalled();
  });

  test("losing the focus before the release disarms and forgets the held keys", () => {
    const open = vi.fn();
    const tap = makeAltMenuTap(open);
    tap.onKey(key("keyDown", "AltLeft"));
    tap.reset();
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).not.toHaveBeenCalled();
    // Alt+Tab away: the Tab release never arrives, and the next lone tap must still work.
    tap.onKey(key("keyDown", "AltLeft"));
    tap.onKey(key("keyDown", "Tab"));
    tap.reset();
    tap.onKey(key("keyDown", "AltLeft"));
    tap.onKey(key("keyUp", "AltLeft"));
    expect(open).toHaveBeenCalledTimes(1);
  });
});

describe("the page's own keys", () => {
  // Node has no KeyboardEvent; the watcher reads only these fields of one.
  const event = (type: string, fields: Record<string, unknown> = {}) => Object.assign(new Event(type), fields);
  const alt = { key: "Alt", code: "AltLeft", ctrlKey: false, shiftKey: false, metaKey: false, repeat: false };

  test("open the menu on a tap and stop when unwatched", () => {
    const open = vi.fn();
    const page = new EventTarget();
    const stop = watchAltMenuTap(page, open);
    page.dispatchEvent(event("keydown", alt));
    page.dispatchEvent(event("keyup", alt));
    expect(open).toHaveBeenCalledTimes(1);

    page.dispatchEvent(event("keydown", alt));
    page.dispatchEvent(event("mousedown"));
    page.dispatchEvent(event("keyup", alt));
    page.dispatchEvent(event("keydown", alt));
    page.dispatchEvent(event("wheel"));
    page.dispatchEvent(event("keyup", alt));
    page.dispatchEvent(event("keydown", alt));
    page.dispatchEvent(event("blur"));
    page.dispatchEvent(event("keyup", alt));
    expect(open).toHaveBeenCalledTimes(1);

    stop();
    page.dispatchEvent(event("keydown", alt));
    page.dispatchEvent(event("keyup", alt));
    expect(open).toHaveBeenCalledTimes(1);
  });

  test("do not open it for Alt with a letter", () => {
    const open = vi.fn();
    const page = new EventTarget();
    watchAltMenuTap(page, open);
    page.dispatchEvent(event("keydown", alt));
    page.dispatchEvent(event("keydown", { ...alt, key: "f", code: "KeyF" }));
    page.dispatchEvent(event("keyup", { ...alt, key: "f", code: "KeyF" }));
    page.dispatchEvent(event("keyup", alt));
    expect(open).not.toHaveBeenCalled();
  });
});
