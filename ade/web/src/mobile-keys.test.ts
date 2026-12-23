// A hardware keyboard on a phone or tablet (MOB-05): T3's key commands and the Return setting.
import { describe, expect, it } from "vitest";
import { createKeyboardWatch, isApple, keyCommand, returnAction, shortcutLabel } from "./mobile-keys";

const key = (key: string, more: Partial<KeyboardEvent> = {}) => ({
  key,
  code:
    more.code ??
    (key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : /^[0-9]$/.test(key) ? `Digit${key}` : key),
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  isComposing: false,
  ...more,
});

describe("key commands", () => {
  it("maps T3's shortcuts with Cmd on Apple devices and Ctrl elsewhere", () => {
    expect(keyCommand(key("k", { metaKey: true }), true)).toEqual({ type: "palette" });
    expect(keyCommand(key("k", { ctrlKey: true }), false)).toEqual({ type: "palette" });
    expect(keyCommand(key("k", { ctrlKey: true }), true)).toBeNull();
    for (let digit = 1; digit <= 9; digit++) {
      expect(keyCommand(key(String(digit), { metaKey: true }), true)).toEqual({ type: "jump", index: digit - 1 });
    }
    expect(keyCommand(key("n", { metaKey: true }), true)).toEqual({ type: "newTask" });
    expect(keyCommand(key("[", { metaKey: true, code: "BracketLeft" }), true)).toEqual({ type: "back" });
    expect(keyCommand(key("\\", { metaKey: true, code: "Backslash" }), true)).toEqual({ type: "toggleSidebar" });
    expect(keyCommand(key("T", { metaKey: true, shiftKey: true }), true)).toEqual({ type: "terminal" });
    expect(keyCommand(key("R", { metaKey: true, shiftKey: true }), true)).toEqual({ type: "review" });
    expect(keyCommand(key("C", { metaKey: true, shiftKey: true }), true)).toEqual({ type: "copyReference" });
    expect(keyCommand(key("z", { metaKey: true }), true)).toEqual({ type: "undo" });
    expect(keyCommand(key("Z", { metaKey: true, shiftKey: true }), true)).toBeNull();
    expect(keyCommand(key("H", { metaKey: true, shiftKey: true }), true)).toEqual({ type: "cycleHost" });
    expect(keyCommand(key("k", { metaKey: true, isComposing: true }), true)).toBeNull();
    expect(keyCommand(key("k"), true)).toBeNull();
    expect(shortcutLabel("palette", true)).toBe("⌘K");
    expect(shortcutLabel("terminal", false)).toBe("Ctrl+Shift+T");
    expect(shortcutLabel("jump", true, 8)).toBe("⌘9");
    expect(isApple("iPad", "")).toBe(true);
    expect(isApple("Linux armv8l", "Android")).toBe(false);
  });

  it("follows the Return setting on a hardware keyboard and starts a line on the on-screen one", () => {
    expect(returnAction(key("Enter"), "send", false)).toBe("send");
    expect(returnAction(key("Enter"), "newline", false)).toBe("newline");
    expect(returnAction(key("Enter", { shiftKey: true }), "send", false)).toBe("newline");
    expect(returnAction(key("Enter", { metaKey: true }), "newline", false)).toBe("send");
    expect(returnAction(key("Enter"), "send", true)).toBe("newline");
    expect(returnAction(key("Enter", { isComposing: true }), "send", false)).toBeNull();
    expect(returnAction(key("a"), "send", false)).toBeNull();
  });

  it("tells an on-screen keyboard from the full viewport", () => {
    const viewport = { height: 800, width: 400, scale: 1 } as VisualViewport;
    const win = { innerWidth: 400, innerHeight: 800, visualViewport: viewport };
    const watch = createKeyboardWatch(win);
    expect(watch.shown()).toBe(false);
    (viewport as { height: number }).height = 450;
    expect(watch.shown()).toBe(true);
    (viewport as { height: number }).height = 760;
    expect(watch.shown()).toBe(false);
  });
});
