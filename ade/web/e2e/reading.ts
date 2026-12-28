// What the tests of a thread do with its text and ask of it in the native app, where a page had ranges, observers and
// styles of single elements.
import type { Locator, Page } from "@playwright/test";
import { expect } from "./app";
import { picture } from "./drawn";
import type { Page as Native } from "./gpui/page";

/** The middle of the words `part` in `place`, one line that begins with its text. */
export async function wordIn(place: Locator, part: string) {
  const text = (await place.textContent()) ?? "";
  const at = text.indexOf(part);
  if (at < 0) throw new Error(`no ${JSON.stringify(part)} in ${JSON.stringify(text)}`);
  const { x, y, width, height } = (await place.boundingBox())!;
  return { x: x + (width * (at + part.length / 2)) / text.length, y: y + height / 2 };
}

/** Selects all of the text of `place` by a drag over it, from before its first letter to after its last. */
export async function dragOver(page: Page, place: Locator) {
  const { x, y, width, height } = (await place.boundingBox())!;
  const half = Math.min(8, height / 2);
  await page.mouse.move(x + 0.5, y + half);
  // A hand rests on the text before it presses: the row under the pointer is drawn by then.
  await new Promise((done) => setTimeout(done, 50));
  await page.mouse.down();
  await page.mouse.move(x + width / 2, y + height / 2, { steps: 3 });
  await page.mouse.move(x + width + 1, y + height - half, { steps: 3 });
  await page.mouse.up();
}

/** Turns the wheel up to the first row: the native tree has what the list draws, and a sent prompt moves to the top. */
export const toTop = (thread: Locator) => turnWheel(thread, -20_000);

/** The same down to the last one. */
export const toEnd = (thread: Locator) => turnWheel(thread, 20_000);

/** Beside the rows: a page an answer drew takes the wheel for itself. */
async function turnWheel(thread: Locator, by: number) {
  const { x, y, width, height } = (await thread.getByRole("log").boundingBox())!;
  await thread.page().mouse.move(x + width - 24, y + height / 2);
  await thread.page().mouse.wheel(0, by);
}

/** Every text `place` takes from now on, and when: a fast turn's words are gone before a test asks for them. */
export function heard(place: Locator) {
  const [said, times]: [string[], number[]] = [[], []];
  let over = false;
  const listening = (async () => {
    let last = await place.textContent();
    while (!over) {
      const now = await place.textContent().catch(() => last);
      if (now !== last) {
        said.push(now ?? "");
        times.push(performance.now());
        last = now;
      }
      await new Promise((done) => setTimeout(done, 20));
    }
  })();
  return {
    said,
    times,
    stop: () => {
      over = true;
      return listening;
    },
  };
}

const selection = (field: Locator) =>
  field
    .page()
    .locator("[data-selection]")
    .filter({ has: field.page().getByRole("textbox", { name: "Message" }) })
    .last();

/** Where the selection in the message field starts and ends, counted as a page counts letters. */
export async function selected(field: Locator) {
  return ((await selection(field).getAttribute("data-selection")) ?? "").split(" ").map(Number);
}

/** Puts the caret of the message field after `at` letters, by its keys. */
export async function caretTo(field: Locator, at: number) {
  const before = [...(await field.inputValue()).slice(0, at)].length;
  await field.press(process.platform === "darwin" ? "Meta+ArrowUp" : "Control+Home");
  for (let i = 0; i < before; i++) await field.press("ArrowRight");
  expect(await selected(field)).toEqual([at, at]);
}

/** Pastes `text` with the keys of a paste, as the system's clipboard has it. */
export async function paste(field: Locator, text: string) {
  const page = field.page();
  await (page as unknown as Native).clipboard(text);
  await page.keyboard.press("ControlOrMeta+v");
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

/** Waits until `place` moves no more. */
export async function still(place: Locator) {
  let last = "";
  await expect
    .poll(
      async () => {
        const before = last;
        last = JSON.stringify(await place.boundingBox());
        return last === before;
      },
      { intervals: [60] },
    )
    .toBe(true);
}

/** The text that is selected in the thread or a panel. */
export const chosen = async (page: Page) => (await (page as unknown as Native).request<string>("selected")).trim();

/** What the app put on its clipboard since the last look at it, `""` when nothing. */
export async function copies(page: Page) {
  const native = page as unknown as Native;
  await native.clipboard("");
  return async () => ((await native.clipboard()) ?? "").trim();
}

/** The width and height of the picture on the app's clipboard. */
export const copiedPicture = (page: Page) => (page as unknown as Native).request<[number, number] | null>("picture");

/** Turns the wheel over `place` by whole lines. */
export const wheelLines = (place: Locator, lines: number) =>
  place.dispatchEvent("wheel", { deltaY: lines, deltaMode: 1 });

/** A line of the thread, as its wheel counts them. */
export const LINE = 24;
/** A line of the message field. */
export const FIELD_LINE = 22.75;

/** How large the window's inside is. */
export const sizeOf = (page: Page) => page.evaluate(() => ({ width: innerWidth, height: innerHeight }));

/** The number on the app's icon in the Dock. */
export const badge = (page: Page) => (page as unknown as Native).request<number>("badge");

/** The hues, in twelfths of the circle, `place` is written in beside its greys. */
export async function hues(place: Locator) {
  const drawn = await picture(place.page());
  const { x, y, width, height } = (await place.boundingBox())!;
  const found = new Set<number>();
  for (const [[r, g, b], count] of drawn.colors([x, y, width, height])) {
    const [most, least] = [Math.max(r, g, b), Math.min(r, g, b)];
    if (most - least < 80 || count < 3) continue;
    const span = most - least;
    const sixth = most === r ? ((g - b) / span + 6) % 6 : most === g ? (b - r) / span + 2 : (r - g) / span + 4;
    found.add(Math.floor(sixth * 2));
  }
  return found;
}

/** How far the round of a corner of `place` reaches along its top side, by its paint. */
export async function roundOf(place: Locator) {
  const drawn = await picture(place.page());
  const { x, y, width } = (await place.boundingBox())!;
  const step = 1 / drawn.scale;
  const ground = drawn.at(x + width / 2, y + step).join();
  let reach = 0;
  while (reach < width / 2 && drawn.at(x + reach, y + step).join() !== ground) reach += step;
  return reach;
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
