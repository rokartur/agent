import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test, expect, newHome, seedIndex, type Launch } from "./app";
import { makeDocument, letter, workbook, slides, odf, epub, silentWave } from "./document-fixture";
import { paintedTheme } from "./theme";

async function open(launch: Launch, archive: Record<string, Promise<Uint8Array>>) {
  const home = newHome();
  const cwd = join(home, "example");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], {
    cwd,
    env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
  });
  for (const [name, bytes] of Object.entries(archive)) writeFileSync(join(cwd, name), await bytes);
  seedIndex(home, [{ id: "sample", title: "Documents", cwd, updated: 1, command: [] }]);
  const app = await launch(home, {}, { inheritEnv: false });
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");
  const select = (name: string) => files.getByRole("treeitem").filter({ hasText: name }).click();
  const back = () => files.getByRole("button", { name: "Back to the files" }).click();
  return { app, files, cwd, select, back };
}

test("a protected ZIP supports one local password attempt at a time without retaining credentials or extracting files", async ({
  launch,
}) => {
  const password = "Only-a-sample";
  const archive = makeDocument({ "notes.txt": "Text only <script>example()</script>" }, password);
  const { app, files, cwd, select } = await open(launch, { "example.zip": archive });
  await select("example.zip");
  const entry = files.getByRole("button", { name: "Open notes.txt" });
  await expect(entry).toBeVisible();
  await entry.click();
  const field = files.getByLabel("File password");
  for (const scheme of ["light", "dark"] as const) {
    await paintedTheme(app.page, scheme);
    await expect(field).toHaveCSS("height", "30px");
    const unlock = files.getByRole("button", { name: "Unlock" });
    await expect(unlock).toHaveCSS("height", "32px");
    await expect(unlock).toHaveCSS("color", "rgb(255, 255, 255)");
  }
  await expect(field).toHaveAttribute("type", "password");
  await expect(field).toHaveAttribute("autocomplete", "off");
  await field.fill("Not-it");
  await field.press("Enter");
  await expect(files.getByRole("alert")).toContainText("Incorrect password");
  await expect(field).toHaveValue("");
  await field.fill(password);
  await field.press("Enter");
  const displayed = files.getByRole("document", { name: "notes.txt" });
  await expect(displayed).toContainText("Text only <script>example()</script>");
  await expect(displayed.locator("script")).toHaveCount(0);
  await files.getByRole("button", { name: "Back to archive" }).click();
  await entry.click();
  await expect(field).toHaveValue("");
  expect(await app.page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain(password);
  expect(readdirSync(cwd).sort()).toEqual([".git", "example.zip"]);
  expect(readFileSync(join(cwd, "example.zip"))).toEqual(Buffer.from(await archive));
  expect(await app.quit()).toBe(0);
});

test("archive images stay inert, invalid images have a fallback and keyboard navigation reaches virtual rows", async ({
  launch,
}) => {
  const picture =
    '<svg xmlns="http://www.w3.org/2000/svg" width="17" height="9"><rect width="17" height="9"/><image href="https://example.invalid/never-load"/><script>window.parent.postMessage("archive-image","*")</script></svg>';
  const members: Record<string, string> = { "pictures/icon.svg": picture, "pictures/broken.png": "Not a PNG" };
  for (let n = 1; n <= 400; n++) members["notes/entry-" + n + ".txt"] = "Example " + n;
  const { app, files, cwd, select } = await open(launch, { "example.zip": makeDocument(members) });
  let requests = 0;
  await app.page.route("https://example.invalid/**", (route) => {
    requests++;
    return route.abort();
  });
  await app.page.evaluate(() =>
    window.addEventListener("message", (event) => {
      if (event.data === "archive-image") document.body.dataset.unexpected = "executed";
    }),
  );
  await select("example.zip");
  const entry = (name: string) => files.getByRole("button", { name: "Open " + name, exact: true });
  const back = files.getByRole("button", { name: "Back to archive" });
  await entry("pictures").click();
  await entry("pictures/icon.svg").click();
  const image = files.getByRole("img", { name: "pictures/icon.svg" });
  await expect(image).toHaveAttribute("src", /^data:image\/svg\+xml;base64,/);
  await expect
    .poll(() => image.evaluate((item: HTMLImageElement) => [item.naturalWidth, item.naturalHeight]))
    .toEqual([17, 9]);
  expect(requests).toBe(0);
  expect(await app.page.locator("body").getAttribute("data-unexpected")).toBeNull();
  await back.click();
  await entry("pictures/broken.png").click();
  await expect(files.getByRole("alert")).toContainText("This image cannot be displayed");
  await expect(files.getByRole("document", { name: "pictures/broken.png" })).toContainText("Not a PNG");
  await back.click();
  await entry("pictures/broken.png").press("Backspace");
  await entry("notes").click();
  const first = entry("notes/entry-1.txt");
  const last = entry("notes/entry-400.txt");
  await expect(first).toBeVisible();
  await expect(last).toHaveCount(0);
  await first.press("End");
  await expect(last).toBeFocused();
  await last.press("Enter");
  await expect(files.getByRole("document", { name: "notes/entry-400.txt" })).toContainText("Example 400");
  await back.click();
  await expect(last).toBeFocused();
  await last.press("ArrowUp");
  await expect(entry("notes/entry-399.txt")).toBeFocused();
  await app.page.keyboard.press("Home");
  await expect(first).toBeFocused();
  expect(readdirSync(cwd).sort()).toEqual([".git", "example.zip"]);
  expect(await app.quit()).toBe(0);
});

test("word-processing and presentation packages render text, emphasis and slides in document order", async ({
  launch,
}) => {
  const { app, files, select, back } = await open(launch, {
    "letter.docx": makeDocument(letter),
    "meeting.pptx": makeDocument(slides),
    "plan.odt": makeDocument({
      "content.xml":
        '<document><body><text><h outline-level="2">Plan</h><p>Prepare minutes</p></text></body></document>',
    }),
    "deck.odp": makeDocument({
      "content.xml":
        '<document><body><presentation><page name="Cover"><p>Title slide</p></page><page><p>End slide</p></page></presentation></body></document>',
    }),
  });
  const reader = files.getByRole("document");
  await select("letter.docx");
  await expect(reader.getByRole("heading", { name: "Agenda", level: 1 })).toBeVisible();
  await expect(reader).toContainText("Bring notes");
  await expect(reader.getByText("notes", { exact: true })).toHaveCSS("font-weight", "700");
  await back();
  await select("plan.odt");
  await expect(reader.getByRole("heading", { name: "Plan", level: 2 })).toBeVisible();
  await expect(reader).toContainText("Prepare minutes");
  await back();
  for (const [path, start, end] of [
    ["meeting.pptx", "First steps", "Summary"],
    ["deck.odp", "Title slide", "End slide"],
  ] as const) {
    await select(path);
    await expect(reader).toContainText(start);
    await files.getByRole("button", { name: "Next slide" }).click();
    await expect(reader).toContainText(end);
    await expect(files.getByRole("button", { name: "Next slide" })).toBeDisabled();
    await files.getByRole("button", { name: "Previous slide" }).click();
    await expect(reader).toContainText(start);
    await back();
  }
  expect(await app.quit()).toBe(0);
});

test("a workbook keeps rows in a worker, virtualizes the viewport and switches to sparse and repeated sheets", async ({
  launch,
}) => {
  const { app, files, select, back } = await open(launch, {
    "data.xlsx": makeDocument(workbook(4000)),
    "grades.ods": makeDocument(odf),
  });
  const grid = files.getByRole("table");
  await select("data.xlsx");
  await expect(grid).toHaveAttribute("aria-label", "Items");
  await expect(grid.getByRole("cell", { name: "Row label" })).toBeVisible();
  expect(await grid.getByRole("row").count()).toBeLessThan(80);
  await grid.evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await expect(grid.getByRole("cell", { name: "Row 4000", exact: true })).toBeVisible();
  expect(await grid.getByRole("row").count()).toBeLessThan(80);
  await files.getByRole("button", { name: "Next sheet" }).click();
  await expect(grid).toHaveAttribute("aria-label", "Totals");
  await expect(grid.getByRole("cell", { name: "TRUE" })).toBeVisible();
  await expect(grid).not.toContainText("SUM");
  await files.getByRole("combobox", { name: "Sheet" }).selectOption({ label: "Items" });
  await expect(grid.getByRole("cell", { name: "Row label" })).toBeVisible();
  await back();
  await select("grades.ods");
  await expect(grid).toHaveAttribute("aria-label", "Grades");
  await expect(grid.getByRole("cell", { name: "Result" })).toHaveCount(4);
  await expect(grid.getByRole("cell", { name: "42" })).toHaveCount(2);
  expect(await app.quit()).toBe(0);
});

test("an EPUB uses its spine and local narration without fetching external resources or opening a protected book", async ({
  launch,
}) => {
  const book = {
    ...epub,
    "Book/contents.opf": epub["Book/contents.opf"]
      .replace('id="first"', 'id="first" media-overlay="speech"')
      .replace("</manifest>", '<item id="speech" href="speech.smil"/></manifest>'),
    "Book/chapters/first.xhtml": epub["Book/chapters/first.xhtml"].replace("<p>", '<p id="one">'),
    "Book/speech.smil":
      '<smil><body><par><text src="chapters/first.xhtml#one"/><audio src="media/voice.wav" clipBegin="0" clipEnd="0.9s"/></par></body></smil>',
    "Book/media/voice.wav": silentWave(),
  };
  const { app, files, select, back } = await open(launch, {
    "sample.epub": makeDocument(book),
    "protected.epub": makeDocument({ ...epub, "META-INF/rights.xml": "<rights/>" }),
    "licensed.epub": makeDocument({ ...epub, "META-INF/license.lcpl": "{}" }),
  });
  const requests: string[] = [];
  await app.page.route("https://example.invalid/**", (route) => {
    requests.push(route.request().url());
    return route.abort();
  });
  await select("sample.epub");
  const reader = files.getByRole("document");
  await expect(reader).toContainText("Chapter one");
  await expect(reader).not.toContainText("Do not display");
  await expect(reader.locator("script,a[href],iframe,object")).toHaveCount(0);
  await expect
    .poll(() => reader.getByRole("img", { name: "Dot" }).evaluate((img: HTMLImageElement) => img.naturalWidth))
    .toBe(1);
  const read = files.getByRole("button", { name: "Read aloud" });
  await expect(read).toBeEnabled();
  expect(await files.locator("audio").evaluate((audio: HTMLAudioElement) => audio.paused)).toBe(true);
  await read.click();
  await expect(reader.locator("[data-narrating]")).toContainText("Chapter one");
  await expect(read).toBeVisible();
  await files.getByRole("button", { name: "Increase reading size" }).click();
  await expect(files.getByText("125%", { exact: true })).toBeVisible();
  await files.getByRole("button", { name: "Next chapter" }).click();
  await expect(reader).toContainText("Chapter two");
  await expect(files.locator("audio")).toHaveCount(0);
  expect(requests).toEqual([]);
  await back();
  await select("protected.epub");
  await expect(files.getByRole("alert")).toContainText("DRM");
  await back();
  await select("licensed.epub");
  await expect(files.getByRole("alert")).toContainText("DRM");
  await expect(files.getByLabel("File password")).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("encrypted and unrecognized disk images report the issue and offer a read-only byte view", async ({ launch }) => {
  const protectedHeader = new Uint8Array(1024);
  protectedHeader.set(new TextEncoder().encode("encrcdsa"));
  const { app, files, select, back } = await open(launch, {
    "encrypted.dmg": Promise.resolve(protectedHeader),
    "unsupported.dmg": Promise.resolve(new Uint8Array(1024)),
  });
  await select("encrypted.dmg");
  await expect(files.getByRole("alert")).toContainText("This disk image is encrypted");
  await files.getByRole("button", { name: "Show bytes" }).click();
  await expect(files.locator('[data-file-preview="hex"]')).toContainText("encrcdsa");
  await back();
  await select("unsupported.dmg");
  await expect(files.getByRole("alert")).toContainText("supported HFS+ volume");
  expect(await app.quit()).toBe(0);
});

const fixtureRoot = process.env.ADE_TEST_DOCUMENTS;
const publicSample = async (...path: string[]) => new Uint8Array(readFileSync(join(fixtureRoot!, ...path)));

test("an HFS+ disk image displays the public sample without extracting, launching or following links", async ({
  launch,
}) => {
  test.skip(!fixtureRoot, "Set ADE_TEST_DOCUMENTS to T3 Nightly 6517's public apps/web/test/fixtures");
  const source = publicSample("disk-images", "demo.dmg");
  const { app, files, select, cwd } = await open(launch, { "example.dmg": source });
  await select("example.dmg");
  const items = files.getByRole("table", { name: "Entries of example.dmg" });
  await expect(items).toContainText("Applications → /Applications");
  await expect(items.getByRole("button", { name: "Open Applications" })).toHaveCount(0);
  const filename = "Demo.app/Contents/MacOS/Demo";
  await expect(items.getByRole("button", { name: "Open " + filename, exact: true })).toHaveCount(0);
  for (const dir of ["Demo.app", "Demo.app/Contents", "Demo.app/Contents/MacOS"]) {
    await items.getByRole("button", { name: "Open " + dir, exact: true }).press("Enter");
    await expect(files.getByRole("button", { name: "Parent folder" })).toBeFocused();
  }
  await items.getByRole("button", { name: "Open " + filename, exact: true }).click();
  await expect(files.getByRole("document", { name: filename })).toContainText("echo demo");
  await files.getByRole("button", { name: "Back to archive" }).click();
  await expect(items).toBeVisible();
  await expect(items.getByRole("button", { name: "Open " + filename, exact: true })).toBeFocused();
  await app.page.keyboard.press("Backspace");
  await expect(items.getByRole("button", { name: "Open Demo.app/Contents/MacOS", exact: true })).toBeVisible();
  expect(readdirSync(cwd).sort()).toEqual([".git", "example.dmg"]);
  expect(readFileSync(join(cwd, "example.dmg"))).toEqual(Buffer.from(await source));
  expect(await app.quit()).toBe(0);
});

test("protected Word and OpenDocument files prompt independently without retaining the supplied password", async ({
  launch,
}) => {
  test.skip(!fixtureRoot, "Set ADE_TEST_DOCUMENTS to T3 Nightly 6517's public apps/web/test/fixtures");
  const { app, files, select, back, cwd } = await open(launch, {
    "word.docx": publicSample("file-passwords", "locked.docx"),
    "writer.odt": publicSample("file-passwords", "locked.odt"),
    "older.docx": publicSample("file-passwords", "standard.docx"),
  });
  await select("word.docx");
  const field = files.getByLabel("File password");
  await expect(field).toHaveAttribute("type", "password");
  await field.fill("incorrect");
  await field.press("Enter");
  await expect(files.getByRole("alert")).toContainText("Incorrect password");
  await expect(field).toHaveValue("");
  await expect(field).toBeFocused();
  // Public synthetic fixture and value from AttachmentFilePreview.office.browser.test.tsx.
  await field.fill("open me");
  await field.press("Enter");
  await expect(files.getByRole("document")).toContainText("Unlocked Word");
  for (const name of ["older.docx", "writer.odt", "word.docx"]) {
    await back();
    await select(name);
    await expect(field).toHaveValue("");
    await expect(files.getByRole("document")).toHaveCount(0);
    if (name === "writer.odt") {
      await field.fill("incorrect");
      await field.press("Enter");
      await expect(files.getByRole("alert")).toContainText("Incorrect password");
      await expect(field).toHaveValue("");
      await expect(field).toBeFocused();
    }
  }
  expect(await app.page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain("open me");
  expect(readdirSync(cwd).sort()).toEqual([".git", "older.docx", "word.docx", "writer.odt"]);
  expect(await app.quit()).toBe(0);
});
