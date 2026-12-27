// What a test reads off a picture of the native window, where a page answered with computed styles.
import type { Locator, Page } from "@playwright/test";
import type { Page as Window } from "./gpui/page";
import type { Color, Picture } from "./gpui/picture";

/** The window as it is drawn now, to read its colors off. */
export const picture = (page: Page) => (page as unknown as Window).picture();

const rgb = (color: Color) => `rgb(${color.join(", ")})`;

/** Reads something off a picture of the window with `locator` in view: its box is `[x, y, width, height]`. */
export async function read<T>(
  locator: Locator,
  what: (drawn: Picture, box: readonly [number, number, number, number]) => T,
): Promise<T> {
  await locator.scrollIntoViewIfNeeded();
  const drawn = await picture(locator.page());
  const { x, y, width, height } = (await locator.boundingBox())!;
  return what(drawn, [x, y, width, height]);
}

/** The color `locator` is painted on: what its upper left corner has the most of. */
export const groundOf = (locator: Locator) =>
  read(locator, (drawn, [x, y, width, height]) =>
    rgb(drawn.colors([x + 4, y + 4, Math.min(24, width - 8), Math.min(8, height - 8)])[0]![0]),
  );

/** The color of the border of `locator`, on its left side. */
export const borderOf = (locator: Locator) =>
  read(locator, (drawn, [x, y, , height]) => rgb(drawn.at(x + 0.25, y + height / 2)));

/** The contrast, as WCAG 2 counts it, of what is written in `locator` with what is painted behind it. */
export const contrastOf = (locator: Locator) =>
  read(locator, (drawn, box) => drawn.contrast([box[0], box[1], box[2], box[3]]));

/** What is painted in a band of 3 around `locator`, where its focus ring stands. */
export async function around(locator: Locator) {
  const drawn = await picture(locator.page());
  const { x, y, width, height } = (await locator.boundingBox())!;
  const bands = [
    [x - 3, y - 3, width + 6, 3],
    [x - 3, y + height, width + 6, 3],
  ] as const;
  return JSON.stringify(bands.map((band) => drawn.colors(band)));
}

/** Whether `locator` is painted otherwise in any of the next pictures. */
export async function moves(locator: Locator, pictures = 4) {
  const now = () => read(locator, (drawn, box) => JSON.stringify(drawn.colors(box)));
  const first = await now();
  for (let i = 0; i < pictures; i++) {
    await locator.page().waitForTimeout(40);
    if ((await now()) !== first) return true;
  }
  return false;
}
