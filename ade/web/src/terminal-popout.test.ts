import { expect, test, vi } from "vitest";
import { followTerminal, publishTerminal, type TerminalSnapshot } from "./terminal-popout";

test("one PTY receives input only from the ready view, with one snapshot before live output", async () => {
  const id = "test-pty";
  const state = { cols: 81, rows: 24, screen: "earlier output", scrollback: 20, cwd: "/tmp", exited: null };
  let capture: ((state: TerminalSnapshot) => void) | undefined;
  let finish: (() => void) | undefined;
  const host = { write: vi.fn(), restart: vi.fn(), resize: vi.fn(), scroll: vi.fn() };
  const subscriber = { output: vi.fn(), status: vi.fn() };
  const publisher = publishTerminal(id, { ...host, capture: (next) => (capture = next) });
  const view = followTerminal(id, {
    ...subscriber,
    restore(snapshot, ready) {
      expect(snapshot).toEqual(state);
      finish = ready;
    },
  });
  try {
    await vi.waitFor(() => expect(capture).toBeDefined());
    expect(publisher.active()).toBe(false);
    publisher.output(new Uint8Array([0x1b]));
    capture!(state);
    expect(publisher.active()).toBe(true);
    await vi.waitFor(() => expect(finish).toBeDefined());
    view.write("must not reach the shell during replay");
    publisher.output(new Uint8Array([42]));
    finish!();
    view.write("hello");
    view.resize(90, 35);
    view.scroll(17);
    publisher.status("Exited");
    view.restart();
    await vi.waitFor(() => expect(host.restart).toHaveBeenCalledOnce());
    expect(host.write.mock.calls).toEqual([["hello"]]);
    expect(host.resize.mock.calls).toEqual([[90, 35]]);
    expect(host.scroll.mock.calls).toEqual([[17]]);
    expect(subscriber.output.mock.calls).toEqual([[new Uint8Array([42])]]);
    expect(subscriber.status.mock.calls).toEqual([["Exited"]]);
  } finally {
    view.close();
    publisher.close();
  }
  expect(publisher.active()).toBe(false);
});

test("returning a tab before its first frame never enables a stale attachment", async () => {
  let capture: ((state: TerminalSnapshot) => void) | undefined;
  const publisher = publishTerminal("fast-return", {
    write: vi.fn(),
    restart: vi.fn(),
    resize: vi.fn(),
    scroll: vi.fn(),
    capture: (next) => (capture = next),
  });
  const view = followTerminal("fast-return", { output: vi.fn(), status: vi.fn(), restore: vi.fn() });
  try {
    await vi.waitFor(() => expect(capture).toBeDefined());
  } finally {
    publisher.close();
    view.close();
  }
  capture!({ cols: 80, rows: 25, screen: "", scrollback: 0, cwd: null, exited: null });
  expect(publisher.active()).toBe(false);
});

test("a completed replay cannot send input or resize after the window has closed", async () => {
  let finish: (() => void) | undefined;
  const host = { write: vi.fn(), restart: vi.fn(), resize: vi.fn(), scroll: vi.fn() };
  const publisher = publishTerminal("closed-during-restore", {
    ...host,
    capture: (ready) => ready({ cols: 81, rows: 24, screen: "history", scrollback: 0, cwd: null, exited: null }),
  });
  const view = followTerminal("closed-during-restore", {
    output: vi.fn(),
    status: vi.fn(),
    restore: (_snapshot, ready) => (finish = ready),
  });
  try {
    await vi.waitFor(() => expect(finish).toBeDefined());
    view.close();
    finish!();
    view.write("late input");
    view.resize(90, 24);
    view.restart();
    expect(host.write).not.toHaveBeenCalled();
    expect(host.resize).not.toHaveBeenCalled();
    expect(host.restart).not.toHaveBeenCalled();
  } finally {
    view.close();
    publisher.close();
  }
});
