import { expect, test } from "vitest";
import { RULE_CONTEXT } from "./keys";
import { keyState, winnerOf } from "./keys-rules";

function command(key: string, multiple: boolean, text = "[]") {
  const { rules } = keyState(text, { ...RULE_CONTEXT, mac: true });
  return winnerOf(
    rules,
    (rule) => rule.stroke.key === key,
    (name) => name === "multipleThreads" && multiple,
  )?.command;
}

test("T3's adjacent thread shortcuts move through the sidebar when it can show another thread", () => {
  expect(command("]", true)).toBe("ade::NextThread");
  expect(command("[", true)).toBe("ade::PreviousThread");
});

test("T3 thread names select conversations and custom keys are independent of ADE tab navigation", () => {
  const config = JSON.stringify([
    { key: "mod+shift+u", command: "thread.next" },
    { key: "mod+shift+y", command: "thread.previous" },
    { key: "mod+shift+g", command: "chat.citeSelection" },
  ]);
  expect(command("u", true, config)).toBe("ade::NextThread");
  expect(command("y", true, config)).toBe("ade::PreviousThread");
  expect(command("g", false, config)).toBe("ade::CiteSelection");
});

test("Ctrl+Tab keeps the single-thread workspace's most recent tab and Ctrl+Shift+Tab goes back through threads", () => {
  const { rules } = keyState(null, { ...RULE_CONTEXT, mac: true });
  const switchTab = (multiple: boolean, shift: boolean) =>
    winnerOf(
      rules,
      (rule) => rule.stroke.key === "tab" && rule.stroke.ctrl && rule.stroke.shift === shift,
      (name) => name === "multipleThreads" && multiple,
    )?.command;
  expect(switchTab(false, false)).toBe("ade::PreviousRecentTab");
  expect(switchTab(true, false)).toBe("ade::NextThread");
  expect(switchTab(true, true)).toBe("ade::PreviousThread");
});

test("numbered thread jumps stay on the desktop outside model selection unless explicitly rebound", () => {
  function digit(slot: number, desktop: boolean, picker: boolean, config: string | null = null) {
    const { rules } = keyState(config, { ...RULE_CONTEXT, mac: true });
    return winnerOf(
      rules,
      (r) => r.stroke.key === String(slot) && r.stroke.meta,
      (name) => (name === "isDesktop" ? desktop : name === "modelPickerOpen" && picker),
    )?.command;
  }
  for (let i = 1; i <= 9; i++) {
    expect(digit(i, true, false)).toBe("ade::JumpThread" + i);
    expect(digit(i, false, false)).toBeUndefined();
    expect(digit(i, true, true)).not.toBe("ade::JumpThread" + i);
    const config = JSON.stringify([{ key: "mod+" + i, command: "thread.jump." + i, when: "isWeb || !isDesktop" }]);
    expect(digit(i, false, false, config)).toBe("ade::JumpThread" + i);
  }
});
