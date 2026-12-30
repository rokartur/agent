// What the tests of a thread do with its text and ask of it in the native app, where a page had ranges, observers and
// styles of single elements.
import type { Locator, Page } from "@playwright/test";
import { expect } from "./app";
import { picture } from "./drawn";
import type { Page as Native } from "./gpui/page";
/** Turns the wheel up to the first row: the native tree has what the list draws, and a sent prompt moves to the top. */
export const toTop = (thread: Locator) => turnWheel(thread, -20_000);
/** Beside the rows: a page an answer drew takes the wheel for itself. */
async function turnWheel(thread: Locator, by: number) {
  const { x, y, width, height } = (await thread.getByRole("log").boundingBox())!;
  await thread.page().mouse.move(x + width - 24, y + height / 2);
  await thread.page().mouse.wheel(0, by);
}

/** The color `place` is drawn in: of what it paints often, the one that differs most from the ground at its corner. */
export async function inkOf(place: Locator) {
  const drawn = await picture(place.page());
  const { x, y, width, height } = (await place.boundingBox())!;
  const ground = drawn.at(x + 0.25, y + 0.25);
  const far = (color: readonly number[]) => color.reduce((sum, part, i) => sum + Math.abs(part - ground[i]!), 0);
  const often = drawn.colors([x, y, width, height]).filter(([, count]) => count >= 4);
  return often.reduce((most, [color]) => (far(color) > far(most) ? color : most), ground).join(", ");
}
/** The text that is selected in the thread or a panel. */
export const chosen = async (page: Page) => (await (page as unknown as Native).request<string>("selected")).trim();

/** What the app put on its clipboard since the last look at it, `""` when nothing. */
export async function copies(page: Page) {
  const native = page as unknown as Native;
  await native.clipboard("");
  return async () => ((await native.clipboard()) ?? "").trim();
}
/** The page the app shows in a system web view under the title `name`: an agent's HTML, or an MCP app. */
export function pageCalled(page: Page, name: string) {
  const ask = async <T>(op: string, fields: Record<string, unknown>) =>
    JSON.parse((await (page as unknown as Native).request<string>(op, { name, ...fields })) ?? "null") as T;
  const frame = async <T>(script: string) => {
    // The web view stands in the window before its page is there.
    const loaded = () => ask<boolean>("frame", { script: `!!document.querySelector("iframe")`, inside: false });
    await expect.poll(() => loaded().catch(() => false)).toBe(true);
    return ask<T>("frame", { script, inside: false });
  };
  /** The value of `script` in the document itself, where it may run scripts. */
  const inside = <T>(script: string) => ask<T>("frame", { script, inside: true });
  const text = (selector: string) =>
    inside<string | null>(`document.querySelector(${JSON.stringify(selector)})?.textContent`).catch(() => null);
  return {
    inside,
    text,
    /** An attribute of the frame the document is in. */
    attribute: (attribute: string) =>
      frame<string | null>(`document.querySelector("iframe")?.getAttribute(${JSON.stringify(attribute)})`),
    /** What the document has for `selector`, read from its source, as its frame runs no script: texts and an attribute. */
    source: (selector: string, attribute = "src") =>
      frame<{ text: string; value: string | null }[]>(
        `Array.from(new DOMParser().parseFromString(document.querySelector("iframe")?.srcdoc ?? "", "text/html")` +
          `.querySelectorAll(${JSON.stringify(selector)}), (found) => ({ text: found.textContent, ` +
          `value: found.getAttribute(${JSON.stringify(attribute)}) }))`,
      ),
    /** Presses the button at `selector` as a hand does. */
    async click(selector: string) {
      const [x, y] = await inside<[number, number]>(
        `(({ x, y, width, height }) => [x + width / 2, y + height / 2])` +
          `(document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect())`,
      );
      await (page as unknown as Native).request("frame_click", { name, at: [x, y] });
    },
    /** Turns the wheel over the page by `by` px, down is positive, as a hand does. */
    async wheel(by: number) {
      const at = await frame<[number, number]>("[innerWidth / 2, innerHeight / 2]");
      await (page as unknown as Native).request("frame_wheel", { name, at, by });
    },
    /** Waits until the text at `selector` is, or is like, `wanted`. */
    says: (selector: string, wanted: string | RegExp, options: { timeout?: number } = {}) =>
      typeof wanted === "string"
        ? expect.poll(() => text(selector), options).toBe(wanted)
        : expect.poll(() => text(selector), options).toMatch(wanted),
  };
}
