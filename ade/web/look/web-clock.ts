import { writeFileSync } from "node:fs";
import type { CDPSession, Page } from "@playwright/test";

/** How far apart the pictures of a movement are, a frame of a 60 Hz screen, and how many are taken of each. */
export const FRAME = 16;
export const FRAMES = 26;

/** The page's time, held still and moved by hand: its timers and frames, and the animations the browser runs itself. */
export class WebClock {
  private cdp?: CDPSession;

  private constructor(private readonly page: Page) {}

  /** Before the page is loaded, since a library keeps the functions it finds then. */
  static async install(page: Page) {
    await page.clock.install();
    // A library starts the browser's animations at a time of the page's clock, which the browser's own does not follow.
    await page.addInitScript(() => {
      const start = Object.getOwnPropertyDescriptor(Animation.prototype, "startTime")!;
      const known = new WeakMap<Animation, number>();
      Object.defineProperty(Animation.prototype, "startTime", {
        ...start,
        get(this: Animation) {
          return known.get(this) ?? start.get!.call(this);
        },
        set(this: Animation, time: number | null) {
          if (time === null || !(globalThis as { held?: boolean }).held) return start.set!.call(this, time);
          known.set(this, time);
          start.set!.call(this, Number(document.timeline.currentTime) - Math.max(0, performance.now() - time));
        },
      });
    });
    return new WebClock(page);
  }

  async hold() {
    const cdp = (this.cdp = await this.page.context().newCDPSession(this.page));
    await cdp.send("Animation.enable");
    await cdp.send("Animation.setPlaybackRate", { playbackRate: 0 });
    await this.page.clock.pauseAt((await this.page.evaluate(() => Date.now())) + 400);
    // From here on a frame of the page falls on every sixteenth millisecond.
    await this.page.evaluate(async () => {
      (globalThis as { held?: boolean }).held = true;
      const { controller } = (globalThis as unknown as Held).__pwClock;
      let drawn = false;
      requestAnimationFrame(() => (drawn = true));
      while (!drawn) await controller.runFor(1);
    });
    await this.by(320);
  }

  /** Stands right before a frame of the page. */
  async before() {
    await this.by(FRAME);
    await this.run(FRAME - 1);
  }

  /** Draws that frame, so that what a step began is at its start in it, as when the step falls between two frames. */
  async frame() {
    await this.run(1);
  }

  /** What the page shows now. Playwright's own picture waits for the clock that stands. */
  async picture(path: string) {
    const { data } = await this.cdp!.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(path, Buffer.from(data, "base64"));
  }

  /** Lets whole frames pass. */
  async by(time: number) {
    for (let gone = 0; gone < time; gone += FRAME) {
      await this.run(FRAME - 1);
      await this.run(1);
    }
  }

  /**
   * Lets `time` pass. As in the browser, an animation moves only where a frame begins, before that frame's callbacks run,
   * and one that starts in between or in the frame is at its start in it.
   */
  private async run(time: number) {
    await this.page.evaluate(
      async ([time, frame]) => {
        const page = globalThis as unknown as Held;
        const { controller } = page.__pwClock;
        const turn = () =>
          new Promise<void>((resolve) => {
            const channel = new MessageChannel();
            channel.port1.onmessage = () => resolve();
            channel.port2.postMessage(0);
          });
        await turn();
        if (time === 1) {
          for (const animation of page.running ?? []) {
            if (animation.playState === "paused" || animation.playState === "finished" || animation.playState === "idle") continue;
            const next = Number(animation.currentTime ?? 0) + frame! * animation.playbackRate;
            const end = Number(animation.effect?.getComputedTiming().endTime ?? 0);
            if (next >= end) animation.finish();
            else animation.currentTime = next;
          }
          await turn();
        }
        await controller.runFor(time!);
        await turn();
        if (time === 1) page.running = document.getAnimations();
      },
      [time, FRAME],
    );
  }
}

type Held = { __pwClock: { controller: { runFor(time: number): Promise<void> } }; running?: Animation[] };
