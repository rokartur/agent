import type { Terminal } from "@xterm/xterm";
import { afterEach, expect, test, vi } from "vitest";
import { HISTORY_LINES, TerminalHistory } from "./terminal-history";

function setup() {
  vi.useFakeTimers();
  const options = { scrollback: HISTORY_LINES, disableStdin: false };
  const write = vi.fn((_value: string | Uint8Array, done: () => void) => done());
  const reset = vi.fn();
  const scrollToLine = vi.fn();
  const active = { type: "normal", baseY: 80, viewportY: 65 };
  const terminal = { options, write, reset, scrollToLine, buffer: { active } } as unknown as Terminal;
  const ticket = { id: "1", key: {} as CryptoKey, iv: new Uint8Array(12) };
  const bytes = new TextEncoder().encode("history");
  const storage = {
    save: vi.fn(async () => ticket),
    read: vi.fn(async () => bytes),
    discard: vi.fn(),
  };
  const failed = vi.fn();
  const ready = vi.fn();
  const history = new TerminalHistory(terminal, () => "history", ready, failed, storage);
  history.setHidden(true);
  return { history, options, storage, ticket, bytes, failed, ready, reset, write, scrollToLine, active };
}

afterEach(() => {
  vi.useRealTimers();
});

test("incoming bytes and a newly visible tab wait on one restore and resume at the previous offset", async () => {
  const { history, options, storage, ready, reset, write, scrollToLine, bytes } = setup();
  await vi.advanceTimersByTimeAsync(600000);
  const a = history.wake();
  history.setHidden(false);
  expect(history.wake()).toBe(a);
  await a;
  expect(storage.read).toHaveBeenCalledOnce();
  expect(reset).toHaveBeenCalledOnce();
  expect(write.mock.calls.map(([chunk]) => chunk)).toEqual(["", bytes]);
  expect(scrollToLine).toHaveBeenCalledWith(65);
  expect(options).toEqual({ scrollback: 5000, disableStdin: false });
  expect(ready.mock.calls).toEqual([[false], [true]]);
  expect(storage.discard).toHaveBeenCalledOnce();
  expect(history.wake()).toBeUndefined();
});

test("a write racing the snapshot invalidates it and never drops the live buffer", async () => {
  const { history, options, storage, ticket } = setup();
  storage.save.mockImplementationOnce(async () => {
    history.wake();
    return ticket;
  });
  await vi.advanceTimersByTimeAsync(600000);
  expect(storage.discard).toHaveBeenCalledWith(ticket);
  expect(options.scrollback).toBe(5000);
  expect(history.wake()).toBeUndefined();
});
