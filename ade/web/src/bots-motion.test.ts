import { expect, test } from "vitest";
import type { BotStatus } from "./bots-model";
import { changeMove, MOVES, restingMove } from "./bots-motion";

test("at rest a figure moves by its status, and a working or failed one takes no turn", () => {
  expect(restingMove("working", false, 0)).toBeNull();
  expect(restingMove("failed", false, 0)).toBeNull();
  expect(restingMove("asks", false, 0)).toBe("ask");
  expect(restingMove("asks", true, 0), "a paused bot still asks").toBe("ask");
  expect(restingMove("paused", true, 0.9), "closed eyes neither blink nor look").toBe("breathe");
  for (const status of ["idle", "unread"] as const)
    expect([0, 0.6, 0.99].map((chance) => restingMove(status, false, chance))).toEqual(["blink", "blinkTwice", "look"]);
});

test("a figure answers a change once, and nothing when its bot starts to work or was read", () => {
  const moves: [BotStatus, BotStatus, string | null][] = [
    ["idle", "idle", null],
    ["idle", "working", null],
    ["unread", "idle", null],
    ["working", "unread", "cheer"],
    ["working", "failed", "shake"],
    ["working", "asks", "ask"],
    ["paused", "idle", "cheer"],
  ];
  for (const [from, to, move] of moves) expect(changeMove(from, to), `${from} to ${to}`).toBe(move);
});

test("every move ends where it began, so a figure never jumps back", () => {
  for (const [name, move] of Object.entries(MOVES))
    for (const { frames } of move) expect(frames.at(-1)!["transform"], name).toBe(frames[0]!["transform"]);
});
