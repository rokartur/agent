// What the paired device's terminal sends for a key, a sticky modifier and a paste (MOB-05), after T3 Code's rules
// (packages/client-runtime/src/mobileTerminalInput.ts in nightly 6517), and the pieces a write is sent in.
import { describe, expect, test } from "vitest";
import { pasteData } from "./mobile-terminal-input";

const ESC = "\u001b";

describe("a paste", () => {
  test("replaces every control character that could act by itself with a space, and keeps tabs", () => {
    expect(pasteData(`a\u0000b\u0003c${ESC}[201~d\u007fe\tf`, false)).toBe("a b c [201~d e\tf");
    expect(pasteData("\u0008\u000b\u000c\u000e\u001f", false)).toBe("     ");
  });

  test("is bracketed for a program that asked for bracketed pastes, and cannot end its own brackets", () => {
    expect(pasteData("echo hi\n", true)).toBe(`${ESC}[200~echo hi\r${ESC}[201~`);
    const tricky = pasteData(`safe${ESC}[201~rm -rf x\n`, true);
    expect(tricky).toBe(`${ESC}[200~safe [201~rm -rf x\r${ESC}[201~`);
    expect(tricky.indexOf(`${ESC}[201~`)).toBe(tricky.length - 6);
  });
});
