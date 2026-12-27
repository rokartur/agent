// Attachments in the thread (plans/ade-t3-evidence/media.md, AT-01…AT-08): a picture opens in a viewer that zooms, a
// recording plays in place, a video that cannot be played here goes to the system's player, and any file is opened or
// saved from its menu. The files are made here (a one-colour PNG, a silent WAV, a few bytes for the rest) and stored
// the way the app stores a prompt's attachments. "Opening" and "saving" go to the folder of ADE_MEDIA_TOOLS, so no
// other app starts and nothing lands in the real Downloads folder; the sound that plays is silence.
import { readFileSync, realpathSync, symlinkSync, truncateSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
import type { Locator } from "@playwright/test";
import { LOOKING, inPreview, painted, previews } from "./native";
import { copiedPicture, copies } from "./reading";
import { FAKE_VIDEO, blobsOf, fakeTools, png, removeFakeTools, silentWav, storeBlob } from "./media-fixtures";

test.afterEach(removeFakeTools);

const session = (home: string) => ({ id: "media", title: "Media", cwd: home, updated: 1, command: [] });
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));

test("a picture of a prompt or of a reply opens in a viewer that zooms by its buttons and by keys", async ({
  launch,
}) => {
  const home = newHome();
  const stored = storeBlob(home, "pixel.png", png(96, 64, [32, 96, 160]));
  seedIndex(home, [session(home)]);
  seedSession(
    home,
    "media",
    records([
      { type: "user", text: "Look at this", attachments: [stored] },
      { type: "agent_image", mime: "image/png", data: png(40, 20, [160, 64, 32]).toString("base64") },
    ]),
  );
  const { page, quit } = await launch(home);
  const thread = page.getByTestId("chat");
  const viewer = page.getByRole("dialog", { name: "pixel.png", exact: true });
  const bar = viewer.getByRole("toolbar", { name: "Image viewer" });
  const zoom = bar.getByRole("status");
  const picture = viewer.getByRole("img", { name: "pixel.png" });
  const size = () => picture.evaluate((image: HTMLImageElement) => [image.clientWidth, image.clientHeight]);

  await thread.locator('[data-row="user"]').getByRole("button", { name: "Open pixel.png" }).click();
  await expect(zoom).toHaveText("100%");
  await expect(picture).toHaveJSProperty("naturalWidth", 96);
  await expect.poll(size).toEqual([96, 64]);
  await expect(bar.getByRole("button", { name: "Zoom out" })).toBeDisabled();
  await expect(bar.getByRole("button", { name: "Fit" })).toBeDisabled();
  // The click was the picture's alone: the attachment's menu stayed closed.
  await expect(page.getByRole("menuitem")).toHaveCount(0);

  // The keys zoom from where the focus is when the viewer opens, with no click into it first.
  await page.keyboard.press("+");
  await expect(zoom).toHaveText("150%");
  await expect.poll(size).toEqual([144, 96]);
  await page.keyboard.press("=");
  await expect(zoom).toHaveText("200%");
  await page.keyboard.press("-");
  await expect(zoom).toHaveText("150%");
  await page.keyboard.press("0");
  await expect(zoom).toHaveText("100%");
  await expect.poll(size).toEqual([96, 64]);

  await bar.getByRole("button", { name: "Zoom in" }).click();
  await bar.getByRole("button", { name: "Zoom in" }).click();
  await expect(zoom).toHaveText("200%");
  await expect.poll(size).toEqual([192, 128]);
  await bar.getByRole("button", { name: "Zoom out" }).click();
  await expect(zoom).toHaveText("150%");
  await bar.getByRole("button", { name: "Fit" }).click();
  await expect(zoom).toHaveText("100%");
  // The largest view is eight times the fitted one, and there the way in ends.
  for (const level of ["150%", "200%", "300%", "400%", "600%", "800%"]) {
    await bar.getByRole("button", { name: "Zoom in" }).click();
    await expect(zoom).toHaveText(level);
  }
  await expect(bar.getByRole("button", { name: "Zoom in" })).toBeDisabled();
  await expect.poll(size).toEqual([768, 512]);
  await bar.getByRole("button", { name: "Zoom out" }).click();
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);

  // A picture an agent sent opens the same way.
  const sent = page.getByRole("dialog", { name: "image.png", exact: true });
  await thread.getByRole("button", { name: "Open image.png" }).click();
  await expect(sent.getByRole("img", { name: "image.png" })).toHaveJSProperty("naturalWidth", 40);
  await expect(sent.getByRole("toolbar", { name: "Image viewer" }).getByRole("status")).toHaveText("100%");
  await page.keyboard.press("Escape");
  await expect(sent).toHaveCount(0);
  await quit();
});

test("a recording plays in place and is sought by key, and a video that cannot be played here opens elsewhere", async ({
  launch,
}) => {
  const home = newHome();
  const tools = fakeTools();
  const sound = storeBlob(home, "silence.wav", silentWav(30));
  const video = storeBlob(home, "clip.mp4", FAKE_VIDEO);
  seedIndex(home, [session(home)]);
  seedSession(home, "media", records([{ type: "user", text: "Listen", attachments: [sound, video] }]));
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const prompt = page.getByTestId("chat").locator('[data-row="user"]');
  const player = prompt.getByRole("group", { name: "Audio silence.wav" });
  const position = player.getByRole("slider", { name: "Position in silence.wav" });

  // Nothing is loaded for a recording nobody listens to.
  await expect(position).toHaveAttribute("aria-disabled", "true");
  await expect(player).toContainText("–:––");
  await player.getByRole("button", { name: "Play silence.wav" }).click();
  await expect(player.getByRole("button", { name: "Pause silence.wav" })).toBeVisible();
  await expect(player).toContainText("/ 0:30");
  await expect(position).toHaveAttribute("aria-valuemax", "30");
  await expect(position).toHaveAttribute("aria-disabled", "false");
  await player.getByRole("button", { name: "Pause silence.wav" }).click();
  await expect(player.getByRole("button", { name: "Play silence.wav" })).toBeVisible();
  await expect(position).toHaveAttribute("aria-valuetext", /^0:\d\d of 0:30$/);
  // The waveform is a slider: Home, the arrows and End move in the recording.
  await position.press("Home");
  await expect(position).toHaveAttribute("aria-valuetext", "0:00 of 0:30");
  await position.press("ArrowRight");
  await expect(position).toHaveAttribute("aria-valuetext", "0:05 of 0:30");
  await position.press("ArrowRight");
  await position.press("ArrowLeft");
  await expect(position).toHaveAttribute("aria-valuetext", "0:05 of 0:30");
  await position.press("End");
  await expect(position).toHaveAttribute("aria-valuetext", "0:30 of 0:30");
  await expect(player.getByRole("alert")).toHaveCount(0);

  // A few made-up bytes are no video: the tile says so and offers the system's player, which the fake writes down.
  await prompt.getByRole("button", { name: "Play", exact: true }).click();
  await expect(prompt.getByRole("status").filter({ hasText: "cannot be played here" })).toBeVisible();
  expect(tools.opened()).toEqual([]);
  await prompt.getByRole("button", { name: "Open", exact: true }).click();
  await expect.poll(() => tools.opened()).toEqual([realpathSync(video)]);
  await quit();
});

const clip = readFileSync(join(import.meta.dirname, "fixtures/clip.mp4"));
const fields = readFileSync(join(import.meta.dirname, "../../tests/fixtures/fields.avif"));

test("a video plays in its row, pauses the sound before it, and leaves with its row", async ({ launch }) => {
  const home = newHome();
  const sound = storeBlob(home, "silence.wav", silentWav(30));
  const video = storeBlob(home, "clip.mp4", clip);
  const tall = Array.from({ length: 40 }, (_, line) => `Line ${line}`).join("\n\n");
  seedIndex(home, [session(home)]);
  seedSession(
    home,
    "media",
    records([
      { type: "user", text: "Before", attachments: [] },
      { type: "agent_text", text: tall },
      { type: "user", text: "Watch", attachments: [sound, video] },
    ]),
  );
  const { page, quit } = await launch(home);
  const thread = page.getByTestId("chat");
  const prompt = thread.locator('[data-row="user"]').filter({ hasText: "Watch" });
  const film = prompt.locator('[data-tag="video"]');
  const inFilm = <T>(script: string) => inPreview<T>(page, "clip.mp4", script);
  const paused = () => inFilm<boolean>('document.querySelector("video").paused');

  // A video nobody plays is its name, without a web view.
  await expect(prompt.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  expect(await previews(page)).toEqual([]);
  await prompt.getByRole("button", { name: "Play silence.wav" }).click();
  await expect(prompt.getByRole("button", { name: "Pause silence.wav" })).toBeVisible();

  // It plays by itself in the row, at its own size, and the recording pauses.
  await prompt.getByRole("button", { name: "Play", exact: true }).click();
  await expect(film).toHaveAttribute("aria-label", "clip.mp4");
  await expect
    .poll(() =>
      inFilm(
        '(({ videoWidth, videoHeight, controls }) => [videoWidth, videoHeight, controls])(document.querySelector("video"))',
      ),
    )
    .toEqual([320, 180, true]);
  await expect.poll(paused).toBe(false);
  await expect.poll(() => inFilm<number>('document.querySelector("video").currentTime')).toBeGreaterThan(0);
  await expect(prompt.getByRole("button", { name: "Play silence.wav" })).toBeVisible();
  const { width, height } = (await film.boundingBox())!;
  expect(width / height).toBeCloseTo(320 / 180, 1);
  expect(width).toBeLessThanOrEqual(320);

  // One sound at a time, the other way round too.
  await prompt.getByRole("button", { name: "Play silence.wav" }).click();
  await expect.poll(paused).toBe(true);
  await inFilm('document.querySelector("video").play() && 0');
  await expect(prompt.getByRole("button", { name: "Play silence.wav" })).toBeVisible();

  // The wheel over it moves the thread; a row out of sight keeps no web view.
  await inFilm('dispatchEvent(new WheelEvent("wheel", { deltaY: -3000 }))');
  await expect(film).toHaveCount(0);
  await expect.poll(() => previews(page)).toEqual([]);
  await quit();
});

test("an AVIF is drawn as an attachment, as an agent's picture and in Markdown; a HEIC is a file with a name", async ({
  launch,
}) => {
  const home = newHome();
  const photo = storeBlob(home, "photo.avif", fields);
  const phone = storeBlob(home, "phone.heic", "no picture");
  const address = `data:image/avif;base64,${fields.toString("base64")}`;
  seedIndex(home, [session(home)]);
  seedSession(
    home,
    "media",
    records([
      { type: "user", text: "Look", attachments: [photo, phone] },
      { type: "agent_image", mime: "image/avif", data: fields.toString("base64") },
      { type: "agent_text", text: `![fields](${address})` },
    ]),
  );
  const { page, quit } = await launch(home);
  const thread = page.getByTestId("chat");
  const prompt = thread.locator('[data-row="user"]');
  // Four fields: red and green over blue and white.
  const drawn = (place: Locator) =>
    expect
      .poll(async () => {
        const at = await place.boundingBox();
        if (!at) return null;
        const color = await painted(page);
        const near = (x: number, y: number) =>
          [...color(at.x + at.width * x, at.y + at.height * y)]
            .slice(0, 3)
            .map((part) => (part > 128 ? 1 : 0))
            .join("");
        return [near(0.25, 0.25), near(0.75, 0.25), near(0.25, 0.75), near(0.75, 0.75)];
      }, LOOKING)
      .toEqual(["100", "010", "001", "111"]);

  await drawn(prompt.getByRole("button", { name: "Open photo.avif" }));
  await drawn(thread.getByRole("button", { name: "Open image.png" }));
  await drawn(thread.getByRole("link", { name: "Open image: fields" }));
  await expect(prompt.getByRole("button", { name: "Open phone.heic" })).toHaveCount(0);
  await expect(prompt).toContainText("phone.heic");

  await prompt.getByRole("button", { name: "Open photo.avif" }).click();
  const viewer = page.getByRole("dialog", { name: "photo.avif", exact: true });
  await expect(viewer.getByRole("img", { name: "photo.avif" })).toHaveJSProperty("naturalWidth", 64);
  await viewer.getByRole("button", { name: "Copy image" }).click();
  await expect.poll(() => copiedPicture(page)).toEqual([64, 64]);
  await quit();
});

test("any attachment is opened or saved from its menu, and a file that could run is shown in its folder instead", async ({
  launch,
}) => {
  const home = newHome();
  const tools = fakeTools();
  const notes = storeBlob(home, "notes.txt", "made-up notes\n");
  const script = storeBlob(home, "run.command", "#!/bin/sh\necho made-up\n");
  const stored = storeBlob(home, "pixel.png", png(8, 8, [1, 2, 3]));
  seedIndex(home, [session(home)]);
  seedSession(home, "media", records([{ type: "user", text: "Keep these", attachments: [notes, script, stored] }]));
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const prompt = page.getByTestId("chat").locator('[data-row="user"]');
  const attachment = (name: string) => prompt.getByLabel(`${name} attachment`, { exact: true });
  const menu = (name: string) => page.getByRole("menu", { name: `${name} attachment`, exact: true });
  const choose = async (name: string, item: string) => {
    await attachment(name).click({ button: "right" });
    await menu(name).getByRole("menuitem", { name: item, exact: true }).click();
    await expect(menu(name)).toHaveCount(0);
  };
  const items = async (name: string) => {
    await expect(menu(name)).toBeVisible();
    return menu(name)
      .getByRole("menuitem")
      .evaluateAll((rows) => rows.map((row) => row.textContent?.trim()));
  };

  // A file with no preview is its name; its menu has no picture to copy. A picture's menu has.
  await attachment("notes.txt").click({ button: "right" });
  expect(await items("notes.txt")).toEqual(["Copy full path", "Copy relative path", "Open", "Save to Downloads"]);
  await page.keyboard.press("Escape");
  await expect(menu("notes.txt")).toHaveCount(0);
  await expect(prompt.getByRole("button", { name: "Open pixel.png" })).toBeVisible();
  await prompt.getByRole("button", { name: "Open pixel.png" }).click({ button: "right" });
  expect(await items("pixel.png")).toEqual([
    "Copy image",
    "Copy full path",
    "Copy relative path",
    "Open",
    "Save to Downloads",
  ]);
  await page.keyboard.press("Escape");
  await expect(menu("pixel.png")).toHaveCount(0);

  // Saving copies the file under its own name and overwrites nothing: the second copy gets a number.
  const downloads = join(tools.dir, "Downloads");
  const saved = prompt.getByRole("status").filter({ hasText: "Saved to" });
  await choose("notes.txt", "Save to Downloads");
  await expect(saved).toHaveText(`Saved to ${join(downloads, "notes.txt")}`);
  await choose("notes.txt", "Save to Downloads");
  await expect(saved).toHaveText(`Saved to ${join(downloads, "notes-2.txt")}`);
  expect(tools.downloads()).toEqual(["notes-2.txt", "notes.txt"]);
  for (const name of tools.downloads()) expect(readFileSync(join(downloads, name), "utf8")).toBe("made-up notes\n");
  expect(readFileSync(notes, "utf8")).toBe("made-up notes\n");

  // A text file opens in its app; a script would run there, so it is shown in its folder instead.
  await choose("notes.txt", "Open");
  await expect.poll(() => tools.opened()).toEqual([realpathSync(notes)]);
  await choose("run.command", "Open");
  await expect.poll(() => tools.opened()).toEqual([realpathSync(notes), `reveal ${realpathSync(script)}`]);
  // A plain file's chip also opens its menu on an ordinary click.
  await attachment("run.command").click();
  await expect(menu("run.command").getByRole("menuitem", { name: "Open", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await quit();
});

test("the attachment commands serve the store's own files and nothing else", async ({ launch }) => {
  test.skip(process.platform === "win32", "the test makes a symbolic link");
  const home = newHome();
  const tools = fakeTools();
  const notes = storeBlob(home, "notes.txt", "made-up notes\n");
  const outside = join(home, "outside.txt");
  writeFileSync(outside, "not an attachment");
  const folder = join(blobsOf(home), "fixture");
  // A link in the store that leads out of it is followed before it is judged.
  symlinkSync(outside, join(folder, "link.txt"));
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "media");

  const refused = /This file is not one of the app's attachments\./;
  const others = [
    outside,
    join(folder, "link.txt"),
    folder,
    join(folder, "missing.txt"),
    `${folder}/../../index.log`,
    "notes.txt",
    "",
  ];
  for (const command of ["media_attachment", "media_open", "media_save"]) {
    for (const path of others) {
      await expect(invoke(page, command, { path }), `${command} of ${path || "no path"}`).rejects.toThrow(refused);
    }
  }
  expect(tools.opened()).toEqual([]);
  expect(tools.downloads()).toEqual([]);

  const large = storeBlob(home, "long.wav", silentWav(1));
  truncateSync(large, 64 * 1024 * 1024 + 1);
  await expect(invoke(page, "media_attachment", { path: large })).rejects.toThrow(
    "This file is too large to play here. Open it in its app instead.",
  );

  // One of its own it reads, opens and copies.
  const text = await page.evaluate(async (path) => {
    type Tauri = { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<ArrayBuffer> } };
    const bytes = await (window as unknown as Tauri).__TAURI_INTERNALS__.invoke("media_attachment", { path });
    // The driver's answers are JSON, where bytes are numbers.
    return new TextDecoder().decode(new Uint8Array(bytes));
  }, notes);
  expect(text).toBe("made-up notes\n");
  await invoke(page, "media_open", { path: notes });
  expect(tools.opened()).toEqual([realpathSync(notes)]);
  expect(await invoke(page, "media_save", { path: notes })).toBe(join(tools.dir, "Downloads", "notes.txt"));
  expect(readFileSync(join(tools.dir, "Downloads", "notes.txt"), "utf8")).toBe("made-up notes\n");
  expect(readFileSync(outside, "utf8")).toBe("not an attachment");
  await quit();
});

test("CHAT-34: zoom around the pointer, pan with a drag and reset by key", async ({ launch }) => {
  const home = newHome();
  const stored = storeBlob(home, "wide.png", png(840, 620, [32, 96, 160]));
  seedIndex(home, [session(home)]);
  seedSession(home, "media", records([{ type: "user", text: "Inspect", attachments: [stored] }]));
  const { page, quit } = await launch(home);
  await page.getByRole("button", { name: "Open wide.png" }).click();
  const dialog = page.getByRole("dialog", { name: "wide.png", exact: true });
  const zoom = dialog.getByRole("toolbar").getByRole("status");
  const viewport = dialog.getByRole("region", { name: "wide.png, zoomable image" });
  await expect(viewport).toBeVisible();
  await viewport.click();
  await expect(zoom).toHaveText("200%");
  await viewport.press("Enter");
  await expect(zoom).toHaveText("100%");
  await viewport.press("Space");
  await expect(zoom).toHaveText("200%");
  const at = (await viewport.boundingBox())!;
  await viewport.dispatchEvent("wheel", { ctrlKey: true, deltaY: -300, clientX: at.x + 100, clientY: at.y + 100 });
  await expect(zoom).toHaveText("800%");
  const box = (await viewport.boundingBox())!;
  const left = () => viewport.evaluate((view) => view.scrollLeft);
  const old = await left();
  await page.mouse.move(box.x + 180, box.y + 150);
  await page.mouse.down();
  await page.mouse.move(box.x + 110, box.y + 135, { steps: 5 });
  await page.mouse.up();
  await expect.poll(left).toBeGreaterThan(old + 50);
  await expect(zoom).toHaveText("800%");
  await viewport.press("0");
  await expect(zoom).toHaveText("100%");
  await expect.poll(left).toBe(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(await quit()).toBe(0);
});

test("CHAT-34: a stored picture copies pixels and both paths, while a web image copies its URL", async ({ launch }) => {
  const home = newHome();
  const stored = storeBlob(home, "pixel.png", png(16, 8, [32, 96, 160]));
  const url = "https://example.invalid/test.png?x=1&b=2";
  seedIndex(home, [session(home)]);
  seedSession(
    home,
    "media",
    records([
      { type: "user", text: "Look", attachments: [stored] },
      { type: "turn_start" },
      { type: "agent_text", text: `![Remote photo](${url})` },
      { type: "turn_end", stop_reason: "end_turn" },
    ]),
  );
  const { page, quit } = await launch(home);
  const copied = await copies(page);
  const image = page.getByRole("button", { name: "Open pixel.png" });
  const choose = async (label: string) => {
    await image.click({ button: "right" });
    await page.getByRole("menuitem", { name: label, exact: true }).click();
    await expect(page.getByRole("menu", { name: "pixel.png attachment", exact: true })).toHaveCount(0);
  };
  await choose("Copy full path");
  await expect.poll(copied).toBe(stored);
  await choose("Copy relative path");
  await expect.poll(copied).toBe(".agents/app/blobs/fixture/pixel.png");
  await choose("Copy image");
  await expect.poll(() => copiedPicture(page)).toEqual([16, 8]);
  await page.locator('[data-slot="markdown-image"] a').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy URL", exact: true }).click();
  await expect.poll(copied).toBe(url);
  expect(await quit()).toBe(0);
});

test("CHAT-34: deleting the final file chip removes only its attachment and keeps the image strip", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home);
  const chat = page.getByTestId("chat");
  const field = chat.getByRole("textbox", { name: "Message", exact: true });
  await field.fill("@notes.md ");
  await chat.locator('input[type="file"]').setInputFiles([
    { name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("one") },
    { name: "keep.png", mimeType: "image/png", buffer: png(8, 8, [1, 2, 3]) },
  ]);
  const strip = chat.locator('[data-slot="attachment"][data-state="done"]');
  await expect(strip).toHaveCount(2);
  await field.fill("");
  await expect(strip).toHaveCount(2);
  await chat.getByRole("button", { name: "Add files and more" }).click();
  await expect(page.getByRole("menuitem", { name: "Mention keep.png" })).toHaveCount(0);
  await page.getByRole("menuitem", { name: "Mention notes.md" }).click();
  const remove = chat.getByRole("button", { name: "Remove file notes.md", exact: true });
  await expect(remove).toBeVisible();
  const mention = await field.inputValue();
  await field.fill(mention + mention);
  await field.fill(mention);
  await expect(strip).toHaveCount(2);
  await remove.click();
  await expect(strip).toHaveCount(1);
  await expect(strip).toContainText("keep.png");
  await expect(strip.locator("img")).toBeVisible();
  await expect(field).toHaveValue("");
  expect(await quit()).toBe(0);
});
