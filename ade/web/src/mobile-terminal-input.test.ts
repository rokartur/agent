// What the paired device's terminal sends for a key, a sticky modifier and a paste (MOB-05), after T3 Code's rules
// (packages/client-runtime/src/mobileTerminalInput.ts in nightly 6517), and the pieces a write is sent in.
import { describe, expect, test } from "vitest";
import {
  BAR_KEYS,
  PLAIN,
  WRITE_BYTES,
  arrow,
  byteLength,
  isInterrupt,
  modified,
  pasteData,
  pieces,
  toggled,
} from "./mobile-terminal-input";

const ESC = "\u001b";
const CTRL = { ctrl: true, alt: false };
const ALT = { ctrl: false, alt: true };
const BOTH = { ctrl: true, alt: true };

describe("the bar of keys a touch keyboard lacks", () => {
  test("has T3 Code's keys in its order, and Ctrl+C of its own", () => {
    expect(BAR_KEYS.map((key) => key.id)).toEqual([
      "up",
      "down",
      "left",
      "right",
      "escape",
      "ctrl",
      "alt",
      "tab",
      "interrupt",
      "clear",
      "tilde",
      "pipe",
      "slash",
      "dash",
      "paste",
      "keyboard",
    ]);
  });

  test("names every key for a screen reader, each once", () => {
    const names = BAR_KEYS.map((key) => key.name);
    expect(names.every((name) => name.length > 1)).toBe(true);
    expect(new Set(names).size).toBe(names.length);
  });

  test("types what a terminal reads for each key that types", () => {
    const typed = Object.fromEntries(BAR_KEYS.flatMap((key) => (key.kind === "text" ? [[key.id, key.data]] : [])));
    expect(typed).toEqual({
      escape: ESC,
      tab: "\t",
      interrupt: "\u0003",
      tilde: "~",
      pipe: "|",
      slash: "/",
      dash: "-",
    });
  });
});

describe("arrows", () => {
  test("are the cursor sequences, and the application ones where a program asked for them", () => {
    expect(arrow("up", PLAIN, false)).toBe(`${ESC}[A`);
    expect(arrow("down", PLAIN, false)).toBe(`${ESC}[B`);
    expect(arrow("right", PLAIN, false)).toBe(`${ESC}[C`);
    expect(arrow("left", PLAIN, false)).toBe(`${ESC}[D`);
    expect(arrow("up", PLAIN, true)).toBe(`${ESC}OA`);
    expect(arrow("left", PLAIN, true)).toBe(`${ESC}OD`);
  });

  test("carry a held modifier as xterm does, in either cursor mode", () => {
    expect(arrow("left", CTRL, false)).toBe(`${ESC}[1;5D`);
    expect(arrow("right", ALT, false)).toBe(`${ESC}[1;3C`);
    expect(arrow("up", BOTH, false)).toBe(`${ESC}[1;7A`);
    expect(arrow("down", CTRL, true)).toBe(`${ESC}[1;5B`);
  });
});

describe("a sticky modifier on the next key", () => {
  test("leaves a key alone when none is held", () => {
    expect(modified("a", PLAIN)).toBe("a");
    expect(modified(`${ESC}[A`, PLAIN)).toBe(`${ESC}[A`);
  });

  test("turns Ctrl and a letter into its control character, whatever the case", () => {
    expect(modified("c", CTRL)).toBe("\u0003");
    expect(modified("C", CTRL)).toBe("\u0003");
    expect(modified("a", CTRL)).toBe("\u0001");
    expect(modified("z", CTRL)).toBe("\u001a");
    expect(modified("d", CTRL)).toBe("\u0004");
  });

  test("knows the control characters that are not letters", () => {
    expect(modified("@", CTRL)).toBe("\u0000");
    expect(modified(" ", CTRL)).toBe("\u0000");
    expect(modified("[", CTRL)).toBe(ESC);
    expect(modified("\\", CTRL)).toBe("\u001c");
    expect(modified("]", CTRL)).toBe("\u001d");
    expect(modified("^", CTRL)).toBe("\u001e");
    expect(modified("_", CTRL)).toBe("\u001f");
    expect(modified("?", CTRL)).toBe("\u007f");
  });

  test("leaves a key Ctrl does not change as it is", () => {
    expect(modified("1", CTRL)).toBe("1");
    expect(modified("é", CTRL)).toBe("é");
    expect(modified("\r", CTRL)).toBe("\r");
  });

  test("sends Alt as Escape before the key, also with Ctrl", () => {
    expect(modified("b", ALT)).toBe(`${ESC}b`);
    expect(modified("\u007f", ALT)).toBe(`${ESC}\u007f`);
    expect(modified("c", BOTH)).toBe(`${ESC}\u0003`);
  });

  test("rewrites an arrow the keyboard sent, in either cursor mode", () => {
    expect(modified(`${ESC}[D`, CTRL)).toBe(`${ESC}[1;5D`);
    expect(modified(`${ESC}OC`, ALT)).toBe(`${ESC}[1;3C`);
    expect(modified(`${ESC}[A`, BOTH)).toBe(`${ESC}[1;7A`);
  });

  test("does not touch more than one character: a word from the keyboard is not a key", () => {
    expect(modified("ls", CTRL)).toBe("ls");
    expect(modified("hello", ALT)).toBe("hello");
    // One character of two code units is still one key.
    expect(modified("😀", ALT)).toBe(`${ESC}😀`);
  });

  test("toggles one modifier and keeps the other", () => {
    expect(toggled(PLAIN, "ctrl")).toEqual(CTRL);
    expect(toggled(CTRL, "ctrl")).toEqual(PLAIN);
    expect(toggled(CTRL, "alt")).toEqual(BOTH);
    expect(toggled(BOTH, "ctrl")).toEqual(ALT);
  });
});

describe("a paste", () => {
  test("types line ends as Return, since a program in raw mode reads a line feed as Ctrl+J", () => {
    expect(pasteData("one\ntwo\r\nthree", false)).toBe("one\rtwo\rthree");
  });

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

  test("of nothing types nothing, bracketed or not", () => {
    expect(pasteData("", false)).toBe("");
    expect(pasteData("", true)).toBe("");
  });
});

describe("the pieces of a write", () => {
  test("count bytes as the computer does", () => {
    expect(byteLength("abc")).toBe(3);
    expect(byteLength("é")).toBe(2);
    expect(byteLength("€")).toBe(3);
    expect(byteLength("😀")).toBe(4);
    // A lone half of a pair is sent as the replacement character.
    expect(byteLength("\ud83d")).toBe(3);
    for (const text of ["zażółć gęślą jaźń", "日本語のテキスト", "😀👍🏽", "a\ud83d"]) {
      expect(byteLength(text)).toBe(new TextEncoder().encode(text).length);
    }
  });

  test("is one piece when it fits, and none when there is nothing", () => {
    expect(pieces("ls -la\r")).toEqual(["ls -la\r"]);
    expect(pieces("")).toEqual([]);
    const whole = "x".repeat(WRITE_BYTES);
    expect(pieces(whole)).toEqual([whole]);
  });

  test("are each within the computer's limit and together what was written", () => {
    expect(WRITE_BYTES).toBe(65_536);
    const text = "x".repeat(WRITE_BYTES + 10);
    const parts = pieces(text);
    expect(parts.map((part) => part.length)).toEqual([WRITE_BYTES, 10]);
    expect(parts.join("")).toBe(text);
  });

  test("never end inside a character, whatever its size", () => {
    for (const text of ["aé€😀b", "😀😀😀😀", "日本語", "a😀"]) {
      for (let limit = 4; limit <= 9; limit++) {
        const parts = pieces(text, limit);
        expect(parts.join(""), `${text} at ${limit}`).toBe(text);
        for (const part of parts) {
          expect(byteLength(part), `${text} at ${limit}`).toBeLessThanOrEqual(limit);
          expect(part, `${text} at ${limit}`).not.toMatch(/^[\udc00-\udfff]|[\ud800-\udbff]$/);
        }
      }
    }
  });

  test("measure bytes, not characters: a megabyte of accents is many pieces", () => {
    const text = "é".repeat(100_000);
    const parts = pieces(text);
    expect(parts.length).toBe(4);
    expect(parts.every((part) => byteLength(part) <= WRITE_BYTES)).toBe(true);
    expect(parts.join("")).toBe(text);
  });
});

test("only Ctrl+C and Ctrl+D by themselves are an interrupt", () => {
  expect(isInterrupt("\u0003")).toBe(true);
  expect(isInterrupt("\u0004")).toBe(true);
  expect(isInterrupt("c")).toBe(false);
  expect(isInterrupt("\u0003\u0003")).toBe(false);
  expect(isInterrupt("a\u0003")).toBe(false);
  expect(isInterrupt("")).toBe(false);
});
