// Drawing on a picture of the draft before it is sent (plans/ade-t3-evidence/media.md, AN-01…AN-08): the strokes,
// arrows and labels land where the pointer put them, the keys choose the tool wherever the dialog's focus is, and Done
// puts the marked copy in the original's place. The pictures are one-colour PNGs made here; what is drawn is read back
// from the window and from the copy the app stored, so nothing is judged by eye.
import { readFileSync } from "node:fs";
import type { Locator, Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";
import { addMenu, attached, png, pngSize, storedBlobs } from "./media-fixtures";
import { LOOKING, painted, PNG } from "./native";

const session = (home: string) => ({
  id: "annotate",
  title: "Annotate",
  cwd: home,
  updated: 1,
  command: [process.env.ADE_APP!, "--fake-agent"],
});

type Spot = readonly [x: number, y: number];
const BLUE = [32, 96, 160, 255];
const RED = [239, 68, 68, 255];
const GREEN = [34, 197, 94, 255];
const NOTHING = [0, 0, 0, 0];

/** Attaches made-up files through the composer's own file input and waits until the app has stored them. */
async function attach(page: Page, files: { name: string; mimeType: string; buffer: Buffer }[], total: number) {
  const thread = page.getByTestId("chat");
  await thread.locator('input[type="file"]').setInputFiles(files);
  await expect(thread.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(total);
}

/** Where the picture is once it stands still: its dialog grows as it opens, and the mouse goes to a point of the window. */
async function place(picture: Locator) {
  await picture.hover({ trial: true });
  return (await picture.boundingBox())!;
}

/** Presses on the picture at `from` and lets go at `to`; both are fractions of its width and height. */
async function drag(page: Page, picture: Locator, from: Spot, to: Spot) {
  const box = await place(picture);
  await page.mouse.move(box.x + box.width * from[0], box.y + box.height * from[1]);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * to[0], box.y + box.height * to[1], { steps: 12 });
  await page.mouse.up();
}

async function click(page: Page, picture: Locator, at: Spot) {
  const box = await place(picture);
  await page.mouse.click(box.x + box.width * at[0], box.y + box.height * at[1]);
}

type Seen = readonly [number | undefined, number | undefined, number | undefined];
/** Whether a pixel shows the paper and no mark: the engine's own rounding aside. */
const same = (one: Seen, other: Seen) => one.every((part, index) => Math.abs(part! - other[index]!) <= 2);

/** The picture as the window draws it. Every mark is over one color, the one at its right edge, where none is made. */
async function shown(picture: Locator) {
  const [box, color] = [(await picture.boundingBox())!, await painted(picture.page())];
  const at = (x: number, y: number) => color(box.x + x, box.y + y);
  return { box, at, paper: at(box.width * 0.98, box.height / 2) };
}

/**
 * The colour of the drawing alone at a point of the picture; transparent where nothing is drawn. The pointer lands on
 * whole pixels of the window, so the line may miss the point's own pixel by one: the most covered of its neighbours
 * counts.
 */
async function inkAt(picture: Locator, [x, y]: Spot) {
  const { box, at, paper } = await shown(picture);
  const [left, top] = [Math.floor(box.width * x) - 1, Math.floor(box.height * y) - 1];
  const pixels = Array.from({ length: 9 }, (_, index) =>
    at(left + (index % 3) + 0.5, top + Math.floor(index / 3) + 0.5),
  );
  const far = (pixel: Seen) => pixel.reduce<number>((sum, part, index) => sum + Math.abs(part! - paper[index]!), 0);
  const most = pixels.reduce((most, pixel) => (far(pixel) > far(most) ? pixel : most));
  if (same(most, paper)) return NOTHING;
  return [RED, GREEN].find((ink) => same(most, [ink[0], ink[1], ink[2]])) ?? [...most, 255];
}

/** How many pixels of the drawing are painted between two heights of the picture. */
async function inkBetween(picture: Locator, top: number, bottom: number) {
  const { box, at, paper } = await shown(picture);
  let marked = 0;
  // The picture's corners are round: the window shows there.
  for (
    let y = Math.max(8, Math.floor(box.height * top));
    y < Math.min(box.height - 8, Math.floor(box.height * bottom));
    y++
  )
    for (let x = 0; x < box.width; x++) if (!same(at(x + 0.5, y + 0.5), paper)) marked++;
  return marked;
}

/** The colours of a stored picture at `points`. */
function coloursOf(bytes: Buffer, points: Spot[]) {
  const { width, data } = PNG.sync.read(bytes) as { width: number; data: Buffer };
  return points.map(([x, y]) => [...data.subarray((y * width + x) * 4, (y * width + x) * 4 + 4)]);
}

const storedPictures = (home: string) => storedBlobs(home, ".png").map((path) => readFileSync(path));

test("a picture of the draft is drawn on by pointer and keys, and Done attaches the marked copy in its place", async ({
  launch,
}) => {
  // Every look at the ink takes a picture of the window: seconds on a busy computer.
  test.setTimeout(180_000);
  const home = newHome();
  const original = png(320, 200, [32, 96, 160]);
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home);
  const dialog = page.getByRole("dialog", { name: "Draw on pixel.png", exact: true });
  const picture = dialog.getByRole("img", { name: "Drawing on pixel.png" });
  const tool = (name: string) =>
    dialog.getByRole("group", { name: "Drawing tool" }).getByRole("button", { name, exact: true });
  const colour = (name: string) =>
    dialog.getByRole("group", { name: "Stroke color" }).getByRole("button", { name, exact: true });
  const undo = dialog.getByRole("button", { name: "Undo", exact: true });
  const label = dialog.getByRole("textbox", { name: "Text label" });
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Keep this draft");

  // A file that is no picture gives nothing to draw on.
  await attach(page, [{ name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("made-up notes\n") }], 1);
  await page.getByRole("button", { name: "Add files and more" }).click();
  await expect(page.getByRole("menuitem", { name: "Annotate an image" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem", { name: "Annotate an image" })).toHaveCount(0);

  await attach(page, [{ name: "pixel.png", mimeType: "image/png", buffer: original }], 2);
  await expect.poll(() => storedPictures(home).map((bytes) => bytes.equals(original))).toEqual([true]);

  // With one picture there is nothing to choose: the drawing opens on it, with the pen in red.
  await addMenu(page, "Annotate an image");
  await expect(picture).toBeVisible();
  await expect(picture).toHaveAttribute("data-width", "320");
  await expect(picture).toHaveAttribute("data-height", "200");
  await expect(tool("Draw")).toHaveAttribute("aria-pressed", "true");
  await expect(colour("Red")).toHaveAttribute("aria-pressed", "true");
  await expect(undo).toBeDisabled();
  expect(await inkBetween(picture, 0, 1)).toBe(0);

  // The dialog holds the focus itself, so the keys choose a tool right after it opens.
  await expect(dialog).toBeFocused();
  for (const [key, name] of [
    ["a", "Arrow"],
    ["r", "Rectangle"],
    ["t", "Text"],
    ["e", "Erase"],
    ["d", "Draw"],
  ]) {
    await page.keyboard.press(key);
    await expect(tool(name)).toHaveAttribute("aria-pressed", "true");
  }
  for (const name of ["Arrow", "Text", "Erase"]) await expect(tool(name)).toHaveAttribute("aria-pressed", "false");

  // Drag in reverse. The eraser must hit the outline, not the transparent interior.
  await page.keyboard.press("r");
  await drag(page, picture, [0.8, 0.8], [0.2, 0.2]);
  await expect.poll(() => inkAt(picture, [0.5, 0.2]), LOOKING).toEqual(RED);
  expect(await inkAt(picture, [0.5, 0.5])).toEqual(NOTHING);
  await page.keyboard.press("e");
  await click(page, picture, [0.5, 0.5]);
  expect(await inkAt(picture, [0.5, 0.2])).toEqual(RED);
  await click(page, picture, [0.5, 0.2]);
  await expect.poll(() => inkBetween(picture, 0, 1), LOOKING).toBe(0);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => inkAt(picture, [0.5, 0.2]), LOOKING).toEqual(RED);
  await page.keyboard.press("ControlOrMeta+z");
  await page.keyboard.press("d");

  // A stroke lands under the pointer, and the undo of the keyboard takes it away again.
  await drag(page, picture, [0.2, 0.5], [0.8, 0.5]);
  await expect.poll(() => inkAt(picture, [0.5, 0.5]), LOOKING).toEqual(RED);
  expect(await inkAt(picture, [0.5, 0.25])).toEqual(NOTHING);
  await expect(undo).toBeEnabled();
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => inkBetween(picture, 0, 1), LOOKING).toBe(0);
  await expect(undo).toBeDisabled();
  await drag(page, picture, [0.2, 0.5], [0.8, 0.5]);
  await expect.poll(() => inkAt(picture, [0.5, 0.5]), LOOKING).toEqual(RED);

  // The keys still choose a tool after a press on the picture, which cannot hold the focus itself.
  await page.keyboard.press("a");
  await expect(tool("Arrow")).toHaveAttribute("aria-pressed", "true");
  await drag(page, picture, [0.2, 0.25], [0.8, 0.25]);
  await expect.poll(() => inkAt(picture, [0.4, 0.25]), LOOKING).toEqual(RED);

  // The eraser removes the one shape it touches, and the Undo button brings it back.
  await page.keyboard.press("e");
  await click(page, picture, [0.4, 0.25]);
  await expect.poll(() => inkAt(picture, [0.4, 0.25]), LOOKING).toEqual(NOTHING);
  expect(await inkAt(picture, [0.5, 0.5])).toEqual(RED);
  await undo.click();
  await expect.poll(() => inkAt(picture, [0.4, 0.25]), LOOKING).toEqual(RED);

  // Another colour is for what is drawn next; what is there keeps its own.
  await colour("Green").click();
  await expect(colour("Green")).toHaveAttribute("aria-pressed", "true");
  await expect(colour("Red")).toHaveAttribute("aria-pressed", "false");
  await tool("Draw").click();
  await drag(page, picture, [0.2, 0.85], [0.8, 0.85]);
  await expect.poll(() => inkAt(picture, [0.5, 0.85]), LOOKING).toEqual(GREEN);
  expect(await inkAt(picture, [0.5, 0.5])).toEqual(RED);

  // A label is typed where the picture was pressed. Its letters are text and choose no tool, and Escape drops the
  // label alone: the drawing stays open with all that was drawn.
  await tool("Text").click();
  expect(await inkBetween(picture, 0.58, 0.8)).toBe(0);
  await click(page, picture, [0.1, 0.6]);
  await expect(label).toBeFocused();
  await page.keyboard.type("date");
  await expect(label).toHaveValue("date");
  await expect(tool("Text")).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Escape");
  await expect(label).toHaveCount(0);
  await expect(dialog).toBeVisible();
  expect(await inkBetween(picture, 0.58, 0.8)).toBe(0);
  expect(await inkAt(picture, [0.5, 0.5])).toEqual(RED);

  // Enter keeps the label and paints it; the focus is the dialog's again, so the next Enter is Done.
  await click(page, picture, [0.1, 0.6]);
  await expect(label).toBeFocused();
  await page.keyboard.type("date");
  await page.keyboard.press("Enter");
  await expect(label).toHaveCount(0);
  await expect.poll(() => inkBetween(picture, 0.58, 0.8), LOOKING).toBeGreaterThan(0);
  await expect(dialog).toBeVisible();
  await expect(dialog).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);

  // The marked copy took the original's place: one picture in the draft, the same size, with the marks painted in.
  await expect(attached(page, /pixel\.png/)).toHaveCount(1);
  await expect(attached(page, /notes\.txt/)).toHaveCount(1);
  await expect(attached(page, /.+/)).toHaveCount(2);
  await expect(draft).toHaveValue("Keep this draft");
  const marked = () => storedPictures(home).filter((bytes) => !bytes.equals(original));
  await expect
    .poll(() => marked().map((bytes) => (bytes.length > 24 ? pngSize(bytes) : null)))
    .toEqual([{ width: 320, height: 200 }]);
  expect(
    coloursOf(marked()[0]!, [
      [160, 100],
      [128, 50],
      [160, 170],
      [4, 4],
      [316, 196],
    ]),
  ).toEqual([RED, RED, GREEN, BLUE, BLUE]);
  await quit();
});

test("the picture to draw on is chosen among several, and leaving without a mark or by Cancel changes nothing", async ({
  launch,
}) => {
  // Every look at the ink takes a picture of the window: seconds on a busy computer.
  test.setTimeout(180_000);
  const home = newHome();
  const first = png(64, 48, [32, 96, 160]);
  const second = png(80, 40, [160, 64, 32]);
  // A name that promises a picture over bytes that are none.
  const broken = Buffer.from("made-up bytes, not a picture");
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home);
  const chooser = page.getByRole("dialog", { name: "Annotate an image", exact: true });
  const drawing = (name: string) => page.getByRole("dialog", { name: `Draw on ${name}`, exact: true });
  const pictureOf = (name: string) => drawing(name).getByRole("img", { name: `Drawing on ${name}` });
  const open = async (name: string) => {
    await addMenu(page, "Annotate an image");
    await chooser.getByRole("button", { name, exact: true }).click();
    await expect(chooser).toHaveCount(0);
    await expect(drawing(name)).toBeVisible();
  };
  const untouched = async () => {
    for (const name of ["first", "second", "broken"])
      await expect(attached(page, new RegExp(`${name}\\.png`))).toHaveCount(1);
    await expect(attached(page, /.+/)).toHaveCount(3);
    expect(
      storedPictures(home)
        .map((bytes) => bytes.toString("base64"))
        .sort(),
    ).toEqual([first, second, broken].map((bytes) => bytes.toString("base64")).sort());
  };

  await attach(
    page,
    [
      { name: "first.png", mimeType: "image/png", buffer: first },
      { name: "second.png", mimeType: "image/png", buffer: second },
      { name: "broken.png", mimeType: "image/png", buffer: broken },
    ],
    3,
  );
  await expect.poll(() => storedPictures(home)).toHaveLength(3);

  // Several pictures: the menu asks which one, and Escape there opens nothing.
  await addMenu(page, "Annotate an image");
  for (const name of ["first.png", "second.png", "broken.png"]) {
    await expect(chooser.getByRole("button", { name, exact: true })).toBeVisible();
  }
  await page.keyboard.press("Escape");
  await expect(chooser).toHaveCount(0);
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Cancel drops what was drawn.
  await open("second.png");
  await expect(pictureOf("second.png")).toHaveAttribute("data-width", "80");
  await drag(page, pictureOf("second.png"), [0.2, 0.5], [0.8, 0.5]);
  await expect.poll(() => inkAt(pictureOf("second.png"), [0.5, 0.5]), LOOKING).toEqual(RED);
  await drawing("second.png").getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(drawing("second.png")).toHaveCount(0);
  await untouched();

  // So does Escape.
  await open("first.png");
  await expect(pictureOf("first.png")).toHaveAttribute("data-width", "64");
  await drag(page, pictureOf("first.png"), [0.2, 0.5], [0.8, 0.5]);
  await expect.poll(() => inkAt(pictureOf("first.png"), [0.5, 0.5]), LOOKING).toEqual(RED);
  await page.keyboard.press("Escape");
  await expect(drawing("first.png")).toHaveCount(0);
  await untouched();

  // Done with nothing drawn attaches no copy, by its button and by Enter alike.
  await open("first.png");
  await expect(pictureOf("first.png")).toBeVisible();
  await drawing("first.png").getByRole("button", { name: "Done", exact: true }).click();
  await expect(drawing("first.png")).toHaveCount(0);
  await untouched();
  await open("first.png");
  await expect(pictureOf("first.png")).toBeVisible();
  await expect(drawing("first.png")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(drawing("first.png")).toHaveCount(0);
  await untouched();

  // A picture that cannot be decoded says so; there is nothing to draw on and nothing to attach.
  await open("broken.png");
  await expect(drawing("broken.png").getByRole("alert")).toHaveText("This image cannot be opened for drawing.");
  await expect(pictureOf("broken.png")).toHaveCount(0);
  await expect(drawing("broken.png").getByRole("button", { name: "Done", exact: true })).toBeDisabled();
  for (const name of ["Draw", "Arrow", "Text", "Erase"]) {
    await expect(drawing("broken.png").getByRole("button", { name, exact: true })).toBeDisabled();
  }
  // The keys choose no tool for a picture that is not there, and Enter neither attaches nor closes.
  await expect(drawing("broken.png")).toBeFocused();
  await page.keyboard.press("a");
  await page.keyboard.press("Enter");
  await expect(drawing("broken.png")).toBeVisible();
  await expect(drawing("broken.png").getByRole("button", { name: "Draw", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await drawing("broken.png").getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(drawing("broken.png")).toHaveCount(0);
  await untouched();
  await quit();
});
