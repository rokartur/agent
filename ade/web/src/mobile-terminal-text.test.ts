// The words and choices of the paired device's terminal screen (MOB-05): the lines Select Text and Attach output
// take from what xterm shows, how a terminal reads in the list, which terminal follows one that went, and the text
// size, after T3 Code nightly 6517 (apps/mobile/src/features/terminal).
import { describe, expect, test } from "vitest";
import type { TerminalSummary } from "./mobile-terminal-host";
import {
  ATTACH_MOST,
  FONT,
  attachment,
  fallbackTerminal,
  fontSizeOf,
  fontStep,
  linesOf,
  readFontSize,
  statusOf,
  subtitleOf,
  writeFontSize,
} from "./mobile-terminal-text";

/** An xterm buffer: each line's text, and whether it continues the line above. */
function buffer(lines: (string | [string, "wrapped"])[]) {
  const rows = lines.map((line) =>
    typeof line === "string" ? { text: line, wrapped: false } : { text: line[0], wrapped: true },
  );
  return {
    length: rows.length,
    getLine(index: number) {
      const row = rows[index];
      return (
        row && { isWrapped: row.wrapped, translateToString: (trim?: boolean) => (trim ? row.text.trimEnd() : row.text) }
      );
    },
  };
}

const summary = (change: Partial<TerminalSummary> = {}): TerminalSummary => ({
  terminal: "a".repeat(32),
  session: "session-1",
  label: "Terminal 1",
  folder: "demo",
  status: "running",
  how: null,
  cols: 80,
  rows: 24,
  created: 1,
  seq: 0,
  ...change,
});

describe("the lines a terminal shows", () => {
  test("are its rows without the padding, and without the empty rows under the last one", () => {
    expect(linesOf(buffer(["user@box:~$ ls   ", "file-a  file-b", "", "progress 100%", "", ""]))).toEqual([
      "user@box:~$ ls",
      "file-a  file-b",
      "",
      "progress 100%",
    ]);
  });

  test("join a line the terminal wrapped, so a long command reads as one line", () => {
    expect(linesOf(buffer(["$ echo aaaaaaaaaa", ["bbbbbbbbbb", "wrapped"], ["cc", "wrapped"], "next"]))).toEqual([
      "$ echo aaaaaaaaaabbbbbbbbbbcc",
      "next",
    ]);
  });

  test("can be the rows of the screen alone", () => {
    const shown = buffer(["old 1", "old 2", "top of screen", ["tail", "wrapped"], "bottom"]);
    expect(linesOf(shown, 2, 5)).toEqual(["top of screentail", "bottom"]);
    // A screen that starts inside a wrapped line starts with what it shows of it.
    expect(linesOf(shown, 3, 5)).toEqual(["tail", "bottom"]);
    expect(linesOf(shown, 4, 99)).toEqual(["bottom"]);
  });

  test("are none for an empty terminal", () => {
    expect(linesOf(buffer([]))).toEqual([]);
    expect(linesOf(buffer(["", "  ", ""]))).toEqual([]);
  });
});

describe("output attached to the session's message", () => {
  test("is T3 Code's reference: the terminal, then each line under its number on the screen", () => {
    expect(attachment("Terminal 2", ["$ make", "ok", "", "done"], 1, 3)).toBe(
      "terminal: Terminal 2 (visible output)\n2 | ok\n3 | \n4 | done",
    );
    expect(attachment("Terminal 1", ["only"], 0, 0)).toBe("terminal: Terminal 1 (visible output)\n1 | only");
  });

  test("takes the range in either order and keeps it on the screen", () => {
    expect(attachment("T", ["a", "b", "c"], 2, 1)).toBe("terminal: T (visible output)\n2 | b\n3 | c");
    expect(attachment("T", ["a", "b", "c"], -4, 99)).toBe("terminal: T (visible output)\n1 | a\n2 | b\n3 | c");
  });

  test("is nothing for lines that say nothing", () => {
    expect(attachment("T", ["", "  "], 0, 1)).toBe("");
    expect(attachment("T", [], 0, 0)).toBe("");
  });

  test("has T3 Code's limit", () => {
    expect(ATTACH_MOST).toBe(64_000);
  });
});

describe("how a terminal reads in the list", () => {
  test("is ready while its shell runs, and says how it ended", () => {
    expect(statusOf(summary())).toBe("Ready");
    expect(statusOf(summary({ status: "exited", how: "Exited with code 2." }))).toBe("Exited");
    expect(subtitleOf(summary())).toBe("Ready · demo");
    expect(subtitleOf(summary({ status: "exited", how: "Exited with code 2." }))).toBe("Exited with code 2. · demo");
    expect(subtitleOf(summary({ status: "exited", how: null, folder: "" }))).toBe("Exited");
  });
});

describe("the terminal that follows one that went", () => {
  const first = summary({ terminal: "1".repeat(32), created: 1 });
  const second = summary({ terminal: "2".repeat(32), created: 2, label: "Terminal 2" });
  const third = summary({ terminal: "3".repeat(32), created: 3, label: "Terminal 3" });

  test("is the running one opened before it, as in T3 Code", () => {
    expect(fallbackTerminal([first, second, third], third.terminal)).toBe(second.terminal);
    expect(fallbackTerminal([first, second, third], second.terminal)).toBe(first.terminal);
  });

  test("is the oldest running one when none was opened before it", () => {
    expect(fallbackTerminal([first, second, third], first.terminal)).toBe(second.terminal);
  });

  test("is never one whose shell ended, nor the one that went", () => {
    const ended = { ...second, status: "exited" as const };
    expect(fallbackTerminal([first, ended, third], third.terminal)).toBe(first.terminal);
    expect(fallbackTerminal([{ ...first, status: "exited" as const }, ended], third.terminal)).toBeNull();
    expect(fallbackTerminal([third], third.terminal)).toBeNull();
    expect(fallbackTerminal([], third.terminal)).toBeNull();
  });
});

describe("the text size", () => {
  test("is T3 Code's: 10.5 at first, 6 to 14 in half steps", () => {
    expect(FONT).toEqual({ least: 6, most: 14, step: 0.5, first: 10.5 });
    expect(fontSizeOf(undefined)).toBe(10.5);
    expect(fontSizeOf(Number.NaN)).toBe(10.5);
    expect(fontSizeOf("11.5")).toBe(11.5);
    expect(fontSizeOf("large")).toBe(10.5);
    expect(fontSizeOf(3)).toBe(6);
    expect(fontSizeOf(40)).toBe(14);
    expect(fontSizeOf(10.26)).toBe(10.5);
  });

  test("steps down and up and stops at its ends", () => {
    expect(fontStep(10.5, -1)).toBe(10);
    expect(fontStep(10.5, 1)).toBe(11);
    expect(fontStep(6, -1)).toBe(6);
    expect(fontStep(14, 1)).toBe(14);
  });

  test("is kept on this device, and is the first size where nothing can be kept", () => {
    const kept = new Map<string, string>();
    const memory = {
      getItem: (key: string) => kept.get(key) ?? null,
      setItem: (key: string, value: string) => void kept.set(key, value),
    };
    expect(readFontSize(memory)).toBe(10.5);
    writeFontSize(memory, 12);
    expect([...kept]).toEqual([["agent-mobile:terminal-font", "12"]]);
    expect(readFontSize(memory)).toBe(12);
    expect(readFontSize(null)).toBe(10.5);
    const refusing = {
      getItem: () => {
        throw new Error("no storage");
      },
      setItem: () => {
        throw new Error("no storage");
      },
    };
    expect(readFontSize(refusing)).toBe(10.5);
    expect(() => writeFontSize(refusing, 12)).not.toThrow();
  });
});
