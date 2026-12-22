import type { Terminal } from "@xterm/xterm";
import { afterEach, expect, test, vi } from "vitest";
import { boundedScreen, HISTORY_LINES, TerminalHistory } from "./terminal-history";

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

test("only ten continuously hidden minutes release a live scrollback", async () => {
  const { history, options, storage, ready } = setup();
  await vi.advanceTimersByTimeAsync(599999);
  history.setHidden(false);
  await vi.advanceTimersByTimeAsync(600001);
  expect(storage.save).not.toHaveBeenCalled();
  history.setHidden(true);
  await vi.advanceTimersByTimeAsync(600000);
  expect(storage.save).toHaveBeenCalledOnce();
  expect(options.scrollback).toBe(0);
  expect(ready).toHaveBeenCalledWith(false);
  history.dispose();
  expect(storage.discard).toHaveBeenCalledOnce();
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

test("a rejected write, alternate screen or empty history never clears the running terminal", async () => {
  const { options, storage, active } = setup();
  storage.save.mockRejectedValueOnce(new Error("quota"));
  await vi.advanceTimersByTimeAsync(600000);
  active.type = "alternate";
  await vi.advanceTimersByTimeAsync(600000);
  active.type = "normal";
  active.baseY = 0;
  await vi.advanceTimersByTimeAsync(600000);
  expect(storage.save).toHaveBeenCalledOnce();
  expect(options.scrollback).toBe(5000);
});

test("failed authenticated read leaves the current screen in place and the shell usable", async () => {
  const { history, storage, failed, reset, options, ready } = setup();
  await vi.advanceTimersByTimeAsync(600000);
  storage.read.mockRejectedValueOnce(new Error("read failed"));
  await history.wake();
  expect(reset).not.toHaveBeenCalled();
  expect(failed).toHaveBeenCalledOnce();
  expect(ready).toHaveBeenLastCalledWith(true);
  expect(options).toEqual({ scrollback: 5000, disableStdin: false });
  expect(storage.discard).toHaveBeenCalledOnce();
});

test("a terminal closed while loading receives no late writes", async () => {
  const { history, storage, reset, ready } = setup();
  await vi.advanceTimersByTimeAsync(600000);
  const pending = history.wake();
  history.dispose();
  await pending;
  expect(reset).not.toHaveBeenCalled();
  expect(ready.mock.calls).toEqual([[false]]);
  expect(storage.discard).toHaveBeenCalledOnce();
});

test("byte budget counts UTF-8 bytes and the authentication tag, not JavaScript characters", () => {
  const full = "ą".repeat(4 * 1024 * 1024);
  const bytes = boundedScreen((lines) => (lines === 5000 ? full : full.slice(0, -8)));
  expect(bytes?.byteLength).toBe(8 * 1024 * 1024 - 16);
});
