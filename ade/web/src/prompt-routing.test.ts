import { expect, test } from "vitest";
import { isCommand, requiresConfirmation, waitsForTurn } from "./prompt-routing";
test("skip absolute paths and empty command names just as the CLI does", () => {
  for (const sample of ["/", "//host/foo", "/usr/bin/ls --version", "/Users/test/app/a.rs why", "/ text", " /help"])
    expect(isCommand(sample), sample).toBe(false);
  for (const sample of ["/help", "/login", "/history project /tmp/test", "/profile:work", "/workspace add /tmp/folder"])
    expect(isCommand(sample), sample).toBe(true);
});
test("confirmation applies only to actual permission modes, including the CLI aliases", () => {
  for (const sample of ["full-access", "bypassPermissions", "full access", "full", "yolo", "FULL"]) {
    expect(requiresConfirmation("mode", sample)).toBe(true);
    expect(requiresConfirmation("model", sample)).toBe(false);
  }
  expect(requiresConfirmation("mode", "ask")).toBe(false);
});

test("mid-turn dispatch uses the command policy from this session, including skills and older snapshots", () => {
  const commands = [
    { name: "help", wait_for_turn: false },
    { name: "rename-title-ai", wait_for_turn: true },
    { name: "skill:test", wait_for_turn: true },
  ];
  expect(waitsForTurn("/rename-title-ai ", commands)).toBe(true);
  expect(waitsForTurn("/help", commands)).toBe(false);
  expect(waitsForTurn("/skill:test x", commands)).toBe(true);
  expect(waitsForTurn("/help", [{ name: "help", wait_for_turn: null }])).toBe(true);
  expect(waitsForTurn("/unknown", commands)).toBe(true);
  expect(waitsForTurn("/detach", [])).toBe(false);
  expect(waitsForTurn("/voice ", [])).toBe(false);
});
