import { expect, test } from "vitest";
import { avatarOf, bodyOf, POSES } from "./bots-figures";
import type { BotStatus } from "./bots-model";
import { changeMove, drawing, MOVES, poseOf, restingMove, type Key, type Move } from "./bots-motion";

const cat = avatarOf("cat", "teal");

test("a figure has its own body until its bot works, asks or fails", () => {
  const body = (status: BotStatus, asleep = false) => poseOf(cat, status, asleep).body;
  for (const status of ["idle", "unread", "paused"] as const) expect(body(status), status).toBe(bodyOf("cat"));
  expect(body("working")).toBe(POSES.mark);
  expect(body("asks")).toBe(POSES.bubble);
  expect(body("failed")).toBe(POSES.puddle);
  expect(body("asks", true), "a paused bot still asks").toBe(POSES.bubble);
  expect(poseOf(cat, "idle", true).eyes).toBe("shut");
  expect(poseOf(cat, "unread", false).eyes).toBe("joy");
});

test("at rest a figure moves by its status, and a working one has its own motion", () => {
  expect(restingMove("working", false, 0)).toBeNull();
  expect(restingMove("asks", true, 0)).toBe("ask");
  expect(restingMove("paused", true, 0.9), "closed eyes neither blink nor look").toBe("breathe");
  expect(restingMove("idle", true, 0.9)).toBe("breathe");
  const idle = new Set(Array.from({ length: 50 }, (_, index) => restingMove("idle", false, index / 49)));
  expect([...idle]).toEqual(["blink", "blinkTwice", "lookLeft", "lookUp", "tilt", "stretch"]);
});

test("a figure answers a change once, and nothing when a result was read", () => {
  const moves: [BotStatus, BotStatus, Move | null][] = [
    ["idle", "idle", null],
    ["unread", "idle", null],
    ["idle", "working", "launch"],
    ["working", "unread", "cheer"],
    ["working", "failed", "shake"],
    ["working", "asks", "ask"],
    ["paused", "idle", "wake"],
  ];
  for (const [from, to, move] of moves) expect(changeMove(from, to), `${from} to ${to}`).toBe(move);
});

test("the keys of a move are in order and the last leaves the pose as it was", () => {
  for (const [name, move] of Object.entries(MOVES)) {
    const keys: readonly Key[] = move;
    expect(
      keys.map((key) => key.at),
      name,
    ).toEqual(keys.map((key) => key.at).toSorted((a, b) => a - b));
    expect(keys.at(-1)!.by, name).toBeUndefined();
  }
});

test("the eyes narrow towards the edge and go behind the body, and only a bot at work shows the mark's bars", () => {
  const look = poseOf(cat, "idle", false);
  const eyes = (yaw: number) => drawing({ rays: look.body, eyes: "open", pose: { ...look.pose, yaw } }, 0).eyes;
  expect(eyes(0).map((eye) => eye.shown)).toEqual([1, 1]);
  expect(eyes(90).map((eye) => eye.shown)).toEqual([1, 0]);
  expect(eyes(180).map((eye) => eye.shown)).toEqual([0, 0]);
  const shown = (status: BotStatus) => {
    const { body, eyes, pose } = poseOf(cat, status, false);
    return drawing({ rays: body, eyes, pose }, 0).bars.filter((bar) => Number(bar.opacity) > 0).length;
  };
  expect(shown("idle")).toBe(0);
  expect(shown("working")).toBe(3);
});
