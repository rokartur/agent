// Attachments in the thread (plans/ade-t3-evidence/media.md, AT-01…AT-08): a picture opens in a viewer that zooms, a
// recording plays in place, a video that cannot be played here goes to the system's player, and any file is opened or
// saved from its menu. The files are made here (a one-colour PNG, a silent WAV, a few bytes for the rest) and stored
// the way the app stores a prompt's attachments. "Opening" and "saving" go to the folder of ADE_MEDIA_TOOLS, so no
// other app starts and nothing lands in the real Downloads folder; the sound that plays is silence.
import { readFileSync, realpathSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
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
  const items = (name: string) =>
    menu(name)
      .getByRole("menuitem")
      .evaluateAll((rows) => rows.map((row) => row.textContent?.trim()));

  // A file with no preview is its name; its menu has no picture to copy. A picture's menu has.
  await attachment("notes.txt").click({ button: "right" });
  expect(await items("notes.txt")).toEqual(["Copy path", "Open", "Save to Downloads"]);
  await page.keyboard.press("Escape");
  await expect(menu("notes.txt")).toHaveCount(0);
  await expect(prompt.getByRole("button", { name: "Open pixel.png" })).toBeVisible();
  await prompt.getByRole("button", { name: "Open pixel.png" }).click({ button: "right" });
  expect(await items("pixel.png")).toEqual(["Copy image", "Copy path", "Open", "Save to Downloads"]);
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

  // One of its own it reads, opens and copies.
  const text = await page.evaluate(async (path) => {
    type Tauri = { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<ArrayBuffer> } };
    const bytes = await (window as unknown as Tauri).__TAURI_INTERNALS__.invoke("media_attachment", { path });
    return new TextDecoder().decode(bytes);
  }, notes);
  expect(text).toBe("made-up notes\n");
  await invoke(page, "media_open", { path: notes });
  expect(tools.opened()).toEqual([realpathSync(notes)]);
  expect(await invoke(page, "media_save", { path: notes })).toBe(join(tools.dir, "Downloads", "notes.txt"));
  expect(readFileSync(join(tools.dir, "Downloads", "notes.txt"), "utf8")).toBe("made-up notes\n");
  expect(readFileSync(outside, "utf8")).toBe("not an attachment");
  await quit();
});
