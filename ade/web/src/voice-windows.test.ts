import { afterEach, describe, expect, it, vi } from "vitest";
import { recordingTurn, type RecordingTurn } from "./voice-windows";

const open: RecordingTurn[] = [];
let count = 0;
const page = (name: string) => {
  const turn = recordingTurn(name);
  open.push(turn);
  return turn;
};
const name = () => `voice-test-${count++}`;

afterEach(() => {
  for (const turn of open.splice(0)) {
    turn.release();
    turn.close();
  }
});

describe("one recording over the windows", () => {
  it("refuses a second window until the first ends, and tells it both times", async () => {
    const lock = name();
    const [main, popOut] = [page(lock), page(lock)];
    expect(await main.take()).toBe(true);
    await vi.waitFor(() => expect(popOut.elsewhere()).toBe(true));
    expect(main.elsewhere()).toBe(false);
    expect(await popOut.take()).toBe(false);
    main.release();
    await vi.waitFor(() => expect(popOut.elsewhere()).toBe(false));
    expect(await popOut.take()).toBe(true);
    await vi.waitFor(() => expect(main.elsewhere()).toBe(true));
  });

  it("tells a window that opens during a recording", async () => {
    const lock = name();
    await page(lock).take();
    const late = page(lock);
    await vi.waitFor(() => expect(late.elsewhere()).toBe(true));
  });

  it("does not stop the recording of another window", async () => {
    const lock = name();
    const [main, popOut] = [page(lock), page(lock)];
    await main.take();
    await popOut.take();
    const stop = vi.fn(async () => {});
    await popOut.whenTaken(stop);
    expect(stop).not.toHaveBeenCalled();
    await main.whenTaken(stop);
    expect(stop).toHaveBeenCalledOnce();
  });

  it("lets go of a turn that was dropped while it was asked for", async () => {
    const lock = name();
    const [main, popOut] = [page(lock), page(lock)];
    const taken = main.take();
    main.release();
    await taken;
    await vi.waitFor(async () => expect(await popOut.take()).toBe(true));
  });
});
