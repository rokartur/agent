import { describe, expect, test, vi } from "vitest";
import {
  ARMED_MS,
  PASTE_AS_TEXT_EVENT,
  installPasteAsText,
  installPrimaryPasteGuard,
  isPasteAsTextShortcut,
  makePasteArm,
  pastePlain,
  requestPasteAsText,
} from "./desktop-paste";

/** A text field as the paste handler reads one: Node has no DOM. */
function field(more: Record<string, unknown> = {}) {
  const typed: string[] = [];
  const element = Object.assign(new EventTarget(), {
    value: "",
    selectionStart: 0,
    selectionEnd: 0,
    setRangeText: (text: string) => void typed.push(text),
    closest: () => null,
    ownerDocument: undefined,
    ...more,
  });
  return { element, typed };
}

function paste(target: unknown, text: string, files = 0) {
  const event = Object.assign(new Event("paste", { cancelable: true }), {
    clipboardData: {
      getData: (kind: string) => (kind === "text/plain" ? text : "<b>rich</b>"),
      files: { length: files },
    },
  });
  Object.defineProperty(event, "target", { value: target });
  return event as unknown as ClipboardEvent;
}

describe("the shortcut", () => {
  const key = (more: Record<string, unknown>) => ({
    key: "v",
    code: "KeyV",
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: true,
    ...more,
  });

  test("is cmd-shift-v on macOS and ctrl-shift-v elsewhere", () => {
    expect(isPasteAsTextShortcut(key({ metaKey: true }), true)).toBe(true);
    expect(isPasteAsTextShortcut(key({ ctrlKey: true }), false)).toBe(true);
    expect(isPasteAsTextShortcut(key({ ctrlKey: true }), true)).toBe(false);
    expect(isPasteAsTextShortcut(key({ metaKey: true }), false)).toBe(false);
    expect(isPasteAsTextShortcut(key({ metaKey: true, ctrlKey: true }), true)).toBe(false);
    expect(isPasteAsTextShortcut(key({ metaKey: true, altKey: true }), true)).toBe(false);
    expect(isPasteAsTextShortcut(key({ metaKey: true, shiftKey: false }), true)).toBe(false);
  });

  test("follows the physical key on a layout that types another letter", () => {
    expect(isPasteAsTextShortcut(key({ key: "М", metaKey: true }), true)).toBe(true);
    expect(isPasteAsTextShortcut(key({ key: "b", metaKey: true }), true)).toBe(false);
  });
});

describe("an armed page", () => {
  test("writes the clipboard's plain text into a text field and hides the paste from every other handler", () => {
    let now = 0;
    const arm = makePasteArm(() => now);
    const { element, typed } = field();
    const big = "x".repeat(40_000);
    arm.arm();
    const event = paste(element, big);
    const stop = vi.spyOn(event, "stopImmediatePropagation");
    expect(pastePlain(event, arm)).toBe(true);
    expect(typed).toEqual([big]);
    expect(event.defaultPrevented).toBe(true);
    expect(stop).toHaveBeenCalled();
    // One request, one paste: the next one is an ordinary paste again.
    expect(pastePlain(paste(element, "again"), arm)).toBe(false);
    expect(typed).toEqual([big]);
    now += 1;
  });

  test("lets an ordinary paste through", () => {
    const arm = makePasteArm(() => 0);
    const { element, typed } = field();
    const event = paste(element, "hello");
    expect(pastePlain(event, arm)).toBe(false);
    expect(event.defaultPrevented).toBe(false);
    expect(typed).toEqual([]);
  });

  test("stops waiting after a second", () => {
    let now = 100;
    const arm = makePasteArm(() => now);
    const { element, typed } = field();
    arm.arm();
    now += ARMED_MS + 1;
    expect(arm.armed()).toBe(false);
    expect(pastePlain(paste(element, "late"), arm)).toBe(false);
    expect(typed).toEqual([]);
  });

  test("leaves a terminal, a read-only field and a rich editor to paste for themselves", () => {
    const arm = makePasteArm(() => 0);
    for (const target of [
      field({ closest: (selector: string) => (selector === ".xterm" ? {} : null) }).element,
      field({ readOnly: true }).element,
      field({ disabled: true }).element,
      Object.assign(new EventTarget(), { closest: () => null }),
      null,
    ]) {
      arm.arm();
      const event = paste(target, "text");
      expect(pastePlain(event, arm)).toBe(false);
      expect(event.defaultPrevented).toBe(false);
    }
  });

  test("types through the document when it can, so undo keeps the paste", () => {
    const arm = makePasteArm(() => 0);
    const execCommand = vi.fn(() => true);
    const { element, typed } = field({ ownerDocument: { execCommand } });
    arm.arm();
    pastePlain(paste(element, "plain"), arm);
    expect(execCommand).toHaveBeenCalledWith("insertText", false, "plain");
    expect(typed).toEqual([]);
  });

  test("pastes nothing, and still nothing else sees it, when the clipboard has no text", () => {
    const arm = makePasteArm(() => 0);
    const { element, typed } = field();
    arm.arm();
    const event = paste(element, "", 1);
    expect(pastePlain(event, arm)).toBe(true);
    expect(event.defaultPrevented).toBe(true);
    expect(typed).toEqual([]);
  });
});

describe("the request", () => {
  test("tells the focused element, arms the page, then asks the app to paste", async () => {
    const order: string[] = [];
    const arm = makePasteArm(() => 0);
    const focused = new EventTarget();
    focused.addEventListener(PASTE_AS_TEXT_EVENT, () => order.push(`told:${arm.armed()}`));
    await requestPasteAsText(focused, arm, async () => void order.push(`paste:${arm.armed()}`));
    expect(order).toEqual(["told:false", "paste:true"]);
  });

  test("reaches a paste handler on the page before a component's own", () => {
    const arm = makePasteArm(() => 0);
    const page = new EventTarget();
    const uninstall = installPasteAsText(page, arm);
    const { element, typed } = field();
    arm.arm();
    page.dispatchEvent(paste(element, "plain"));
    expect(typed).toEqual(["plain"]);
    uninstall();
    arm.arm();
    page.dispatchEvent(paste(element, "after"));
    expect(typed).toEqual(["plain"]);
  });
});

describe("the middle-click switch", () => {
  const mouseUp = (button: number) => Object.assign(new Event("mouseup", { cancelable: true }), { button });

  test("keeps a middle click from pasting the selection, and no other button from anything", () => {
    const page = new EventTarget();
    const uninstall = installPrimaryPasteGuard(page);
    const middle = mouseUp(1);
    const left = mouseUp(0);
    page.dispatchEvent(middle);
    page.dispatchEvent(left);
    expect(middle.defaultPrevented).toBe(true);
    expect(left.defaultPrevented).toBe(false);
    uninstall();
    const later = mouseUp(1);
    page.dispatchEvent(later);
    expect(later.defaultPrevented).toBe(false);
  });
});
