import type { Page as NativePage } from "../e2e/gpui/page";
import { FRAME } from "./web-clock";

const pause = (time: number) => new Promise((resolve) => setTimeout(resolve, time));

/** Lets whole frames of the app pass, which draws them only when it is told to. */
export async function by(page: NativePage, time: number) {
  for (let gone = 0; gone < time; gone += FRAME) {
    for (let left = FRAME; left > 0; await pause(2)) left = await page.request<number>("clock", { by: left });
    await page.request("clock", { frame: true });
  }
}
