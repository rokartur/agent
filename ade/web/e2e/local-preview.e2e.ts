import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedDocked as seedIndex, test, type Launch } from "./app";
import { EDITOR } from "./editor";
import { silentWave } from "./document-fixture";
import { bait, inPreview, LOOKING, painted, previews } from "./native";
import { paintedTheme } from "./theme";

async function open(launch: Launch, prepare: (cwd: string) => void) {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], {
    cwd,
    env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
  });
  prepare(cwd);
  seedIndex(home, [{ id: "local", title: "Local previews", cwd, updated: 1, command: [] }]);
  const app = await launch(home, { ADE_MEDIA_TOOLS: home }, { inheritEnv: false });
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");
  const item = (name: string) => files.getByRole("treeitem").filter({ hasText: name });
  const back = () => files.getByRole("button", { name: "Back to the files" }).click();
  return { app, cwd, files, item, back, home };
}

test("the project file list stays lazy until the Files tab needs the repository", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], {
    cwd,
    env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
  });
  writeFileSync(join(cwd, "example.txt"), "Example");
  // Observe the actual Git process, without replacing Git, the query or the IPC handler.
  const trace = join(home, "git-events.jsonl");
  writeFileSync(trace, "");
  const listings = () =>
    readFileSync(trace, "utf8")
      .split("\n")
      .filter((line) => line.includes('"ls-files"') && line.includes('"--cached"') && line.includes('"--others"'));
  seedIndex(
    home,
    ["first", "second"].map((id, index) => ({ id, title: id, cwd, updated: 2 - index, command: [] })),
  );
  const app = await launch(home, { GIT_TRACE2_EVENT: trace }, { inheritEnv: false });
  const { page } = app;
  await page.locator('[data-session="second"]').click();
  await page.locator('[data-session="first"]').click();
  await expect(page.getByTestId("files")).not.toBeVisible();
  expect(listings()).toHaveLength(0);
  await page.locator('[data-tab="files"]').click();
  await expect(page.getByTestId("files").getByRole("treeitem").filter({ hasText: "example.txt" })).toBeVisible();
  expect(listings().length).toBeGreaterThan(0);
  expect(await app.quit()).toBe(0);
});

test("a multi-million-line preview reaches its last row and finds text beyond the browser layout limit", async ({
  launch,
}) => {
  const { app, files, item } = await open(launch, (cwd) =>
    writeFileSync(
      join(cwd, "long.log"),
      "first row\n" + "aa\n".repeat(1_799_999) + "far match\n" + "bb\n".repeat(199_998) + "last row\n",
    ),
  );
  await item("long.log").click();
  const text = files.getByRole("document", { name: "long.log, 2,000,000 lines" });
  await expect(text).toContainText("first row");
  await text.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await expect(text.locator('[data-row="1999999"]')).toContainText("last row");
  await expect(text.locator('[data-row="1999999"]')).toBeInViewport();
  await app.page.keyboard.press("ControlOrMeta+f");
  const search = files.getByRole("textbox", { name: "Find in file" });
  await search.fill("far match");
  await expect(text.locator('[data-row="1800000"]')).toBeInViewport();
  await expect(text.locator('[data-row="1800000"]')).toContainText("far match");
  await search.press("Escape");
  await text.evaluate((el) => {
    el.scrollTop = 0;
  });
  await expect(text.locator('[data-row="0"]')).toBeInViewport();
  expect(await text.locator("[data-row]").count()).toBeLessThan(200);
  expect(await app.quit()).toBe(0);
});

test("local HTML is an opaque document without active controls, navigation, external loads or application IPC", async ({
  launch,
}) => {
  const outside = await bait();
  const { app, files, item, back } = await open(launch, (cwd) =>
    writeFileSync(
      join(cwd, "page.html"),
      `<!doctype html><html><head><title>Fixture</title></head><body><h1>Document</h1><a href="${outside.url}/path">A link</a>` +
        '<script src="./page.js"></script><link rel="stylesheet" href="./page.css"><img src="./page.png">' +
        `<script>document.body.innerText="Changed";</script><form action="${outside.url}/post"><input></form>` +
        `<img src="${outside.url}/image"><iframe src="${outside.url}/frame"></iframe></body></html>`,
    ),
  );
  await item("page.html").click();
  const frame = files.getByRole("document", { name: "page.html" });
  await expect(frame).toBeVisible();
  const page = () =>
    inPreview<unknown>(
      app.page,
      "page.html",
      `({
        heading: document.querySelector("h1").getClientRects().length,
        link: [...document.querySelectorAll("a")].filter((node) => node.getClientRects().length).map((node) => node.innerText),
        active: document.querySelectorAll("script,form,input,iframe,object,base,[href],[src]").length,
        origin: window.origin,
        app: "__TAURI_INTERNALS__" in window,
      })`,
    );
  const inert = { heading: 1, link: ["A link"], active: 0, origin: "null", app: false };
  await expect.poll(page).toEqual(inert);
  expect(outside.fetched).toEqual([]);
  await files.getByRole("button", { name: "Open file in preview browser" }).click();
  const opened = app.page.getByTestId("document").getByRole("document", { name: "page.html" });
  await expect(opened).toBeVisible();
  // The newest of the two views of the file.
  await expect.poll(page).toEqual(inert);
  await app.page.locator('[data-tab="files"]').click();
  await expect(frame).toBeVisible();
  expect(outside.fetched).toEqual([]);
  await back();
  await expect(frame).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("the file menu adds a mention to the current chat without submitting it or replacing the text", async ({
  launch,
}) => {
  const { app, item } = await open(launch, (cwd) => writeFileSync(join(cwd, "notes.md"), "# Sample"));
  const composer = app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await composer.fill("Read this ");
  await item("notes.md").click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Add to chat" }).click();
  await expect(composer).toHaveValue("Read this @notes.md ");
  await expect(composer).toBeFocused();
  expect(await app.quit()).toBe(0);
});

test("dragging a workspace file to the composer appends one mention and preserves selected text", async ({
  launch,
}) => {
  const { app, files } = await open(launch, (cwd) => writeFileSync(join(cwd, "notes.md"), "# Sample"));
  const composer = app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await composer.fill("Read this first");
  await composer.evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(5, 10));
  const row = files.locator('[data-item-path="notes.md"]');
  await row.dragTo(composer);
  await expect(composer).toHaveValue("Read this first @notes.md ");
  await expect(composer).toBeFocused();
  await expect(app.page.getByTestId("chat").locator('[data-slot="attachment"]')).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("empty folders remain visible, and shift ranges drag all selected files in tree order", async ({ launch }) => {
  const { app, files, item } = await open(launch, (cwd) => {
    mkdirSync(join(cwd, "docs", "empty"), { recursive: true });
    mkdirSync(join(cwd, "ignored"));
    writeFileSync(join(cwd, ".gitignore"), "ignored/\n");
    for (const name of ["sample10.txt", "sample2.txt", "sample1.txt", "Other.txt"])
      writeFileSync(join(cwd, name), "fixture");
  });
  const composer = app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await expect(item("ignored")).toHaveCount(0);
  await item("docs").click();
  await expect(item("empty")).toBeVisible();
  await item("empty").click();
  await expect(files.locator(EDITOR)).toHaveCount(0);
  await item("sample1.txt").click({ modifiers: ["ControlOrMeta"] });
  await item("sample10.txt").click({ modifiers: ["Shift"] });
  await expect(files.getByRole("treeitem", { selected: true })).toHaveCount(3);
  // The tree has the keyboard, at the row last clicked: the one over it is the next in order.
  const current = files.locator("[data-current]");
  await expect(current).toHaveAccessibleName("sample10.txt");
  await app.page.keyboard.press("ArrowUp");
  await expect(current).toHaveAccessibleName("sample2.txt");
  await app.page.keyboard.press("ControlOrMeta+Space");
  await expect(files.getByRole("treeitem", { selected: true })).toHaveCount(2);
  await app.page.keyboard.press("ControlOrMeta+Space");
  await files.locator('[data-item-path="sample2.txt"]').dragTo(composer);
  await expect(composer).toHaveValue("@sample1.txt @sample2.txt @sample10.txt ");
  await files.getByRole("tree").focus();
  await app.page.keyboard.press("Escape");
  await expect(files.getByRole("treeitem", { selected: true })).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("Mermaid can switch between source and diagram, expand and recover after an unsupported document", async ({
  launch,
}) => {
  const graph = "flowchart LR\nA[Inbox] --> B[Archive]";
  const { app, files, cwd, item } = await open(launch, (cwd) => writeFileSync(join(cwd, "paths.mmd"), graph));
  await item("paths.mmd").click();
  const diagram = files.getByRole("button", { name: "Expand diagram" });
  await expect(diagram.getByRole("img", { name: "Mermaid diagram" })).toBeVisible();
  await expect.poll(async () => (await diagram.getByRole("img").boundingBox())?.width).toBeGreaterThan(100);
  await diagram.click();
  const detail = app.page.getByRole("dialog", { name: "Mermaid diagram" });
  await expect(detail.getByRole("img")).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(detail).toHaveCount(0);
  await files.getByRole("button", { name: "Show Mermaid source" }).click();
  await expect(files.locator(EDITOR)).toContainText("A[Inbox]");
  await files.getByRole("button", { name: "Show rendered diagram" }).click();
  await expect(diagram).toBeVisible();
  writeFileSync(join(cwd, "paths.mmd"), "%%{init: {}}%%\n" + graph);
  await expect(files.getByRole("alert")).toContainText("Show Mermaid source");
  writeFileSync(join(cwd, "paths.mmd"), "sequenceDiagram\nPat->>Robin: Ready?");
  await expect(diagram).toBeVisible();
  expect(await app.quit()).toBe(0);
});

test("a repaired sound file loads, stays paused and keeps its position on unrelated changes", async ({ launch }) => {
  const { app, files, cwd, item, back } = await open(launch, (cwd) => writeFileSync(join(cwd, "audio.wav"), "Broken"));
  await item("audio.wav").click();
  await expect(files.getByRole("alert")).toContainText("This audio format cannot be played");
  writeFileSync(join(cwd, "audio.wav"), silentWave());
  await expect.poll(() => previews(app.page)).toEqual(["audio.wav"]);
  const audio = <T>(script: string) =>
    inPreview<T>(
      app.page,
      "audio.wav",
      `(() => { const node = document.querySelector("audio[controls]"); ${script} })()`,
    );
  await expect.poll(() => audio("return node.getClientRects().length")).toBe(1);
  await expect.poll(() => audio("return node.duration")).toBe(1);
  const reveal = files.getByRole("button", { name: "Show file explorer" });
  if (await reveal.isVisible()) await reveal.click();
  // A mark on the element: the one that plays later is still this one.
  const original = await audio<string>("node.currentTime = 0.5; node.dataset.mark = 'first'; return node.currentSrc");
  // The file's own bytes, by an address only this view answers; WebKitGTK's player takes them from the page.
  expect(original).toMatch(/^(blob:)?(adepreview:|http:\/\/adepreview\.localhost)/);
  writeFileSync(join(cwd, "unrelated.txt"), "another document");
  await expect(item("unrelated.txt")).toBeVisible();
  await expect
    .poll(() => audio("return [node.currentSrc, node.currentTime, node.paused, node.dataset.mark]"))
    .toEqual([original, 0.5, true, "first"]);
  await back();
  await expect.poll(() => previews(app.page)).toEqual([]);
  expect(await app.quit()).toBe(0);
});

test("replacing a damaged font displays the five sample sizes", async ({ launch }) => {
  const { app, files, cwd, item } = await open(launch, (cwd) => writeFileSync(join(cwd, "sample.ttf"), "Broken"));
  await item("sample.ttf").click();
  await expect(files.getByRole("alert")).toContainText("This font cannot be read");
  copyFileSync(
    join(import.meta.dirname, "../../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf"),
    join(cwd, "sample.ttf"),
  );
  const heading = files.getByRole("heading", { name: "Font preview" });
  await expect(heading).toBeVisible();
  // Each part says its size, and stands as high as so many of its lines, 1.4 times as high as the letters.
  const alphabet = files.locator("[data-size]").filter({ hasText: "ABCDEFGHIJKLMNOPQRSTUVWXYZ" });
  await expect(alphabet).toHaveAttribute("data-size", "24");
  const samples = files.locator("[data-size]").filter({ hasText: "The quick brown fox jumps over the lazy dog." });
  await expect(samples).toHaveCount(5);
  const sizes = [];
  for (const part of [alphabet, ...(await samples.all())]) {
    const size = Number(await part.getAttribute("data-size"));
    const lines = (await part.boundingBox())!.height / (size * 1.4);
    expect(lines).toBeGreaterThan(0.9);
    expect(lines).toBeCloseTo(Math.round(lines), 1);
    sizes.push(size);
  }
  expect(sizes).toEqual([24, 12, 16, 24, 40, 64]);
  expect(await app.quit()).toBe(0);
});

// A valid archive with one empty document. A stored entry with no data has a zero CRC.
function archive() {
  const name = Buffer.from("notes/README.md");
  const header = Buffer.alloc(30);
  header.writeUInt32LE(0x04034b50);
  header.writeUInt16LE(20, 4);
  header.writeUInt16LE(name.length, 26);
  const central = Buffer.alloc(46);
  central.writeUInt32LE(0x02014b50);
  central.writeUInt16LE(20, 4);
  central.writeUInt16LE(20, 6);
  central.writeUInt16LE(name.length, 28);
  const trailer = Buffer.alloc(22);
  trailer.writeUInt32LE(0x06054b50);
  trailer.writeUInt16LE(1, 8);
  trailer.writeUInt16LE(1, 10);
  trailer.writeUInt32LE(central.length + name.length, 12);
  trailer.writeUInt32LE(header.length + name.length, 16);
  return Buffer.concat([header, name, central, name, trailer]);
}

test("a local archive lists its entries and its bytes can be viewed without unpacking it", async ({ launch }) => {
  const { app, files, item, back } = await open(launch, (cwd) => writeFileSync(join(cwd, "example.zip"), archive()));
  await item("example.zip").click();
  const table = files.getByRole("table", { name: "Entries of example.zip" });
  const parent = files.getByRole("button", { name: "Parent folder" });
  await expect(parent).toBeDisabled();
  await table.getByRole("button", { name: "Open notes", exact: true }).click();
  await expect(parent).toBeFocused();
  await expect(table.getByRole("row").filter({ hasText: "README.md" })).toContainText("0 bytes");
  await expect(table.getByRole("button", { name: "Open notes/README.md" })).toBeVisible();
  await parent.press("Enter");
  await expect(parent).toBeDisabled();
  await expect(table.getByRole("button", { name: "Open notes", exact: true })).toBeVisible();
  await files.getByRole("button", { name: "Show bytes" }).click();
  await expect(files.getByRole("document", { name: "Bytes of example.zip" })).toContainText("00000000  50 4b 03 04");
  await back();
  await expect(item("notes/README.md")).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("notebook preview renders Markdown and stored output, never rich active content", async ({ launch }) => {
  const notebook = JSON.stringify({
    nbformat: 4,
    nbformat_minor: 5,
    metadata: {},
    cells: [
      { cell_type: "markdown", source: ["# Notebook sample"] },
      {
        cell_type: "code",
        source: ["print(6 * 7)"],
        execution_count: 7,
        outputs: [
          { output_type: "stream", name: "stdout", text: ["Result: 42\n"] },
          {
            output_type: "display_data",
            data: { "text/plain": "A plain result", "text/html": "<form>Interactive version</form>" },
          },
        ],
      },
    ],
  });
  const { app, files, item } = await open(launch, (cwd) => writeFileSync(join(cwd, "example.ipynb"), notebook));
  await item("example.ipynb").click();
  await expect(files.getByRole("heading", { name: "Notebook sample" })).toBeVisible();
  const cell = files.getByRole("region", { name: "Cell 2" });
  await expect(cell).toContainText("[7]");
  await expect(cell).toContainText("print(6 * 7)");
  await expect(cell).toContainText("Result: 42");
  await expect(cell).toContainText("A plain result");
  expect(await previews(app.page)).toEqual([]);
  await expect(cell).not.toContainText("Interactive version");
  expect(await app.quit()).toBe(0);
});

// Optional synthetic test frame. No camera, microphone, system audio or personal media.
if (process.env.ADE_TEST_FFMPEG) {
  test("a short local WebM exposes controls and never starts playing on its own", async ({ launch }) => {
    const { app, item, back } = await open(launch, (cwd) => {
      execFileSync(process.env.ADE_TEST_FFMPEG!, [
        "-nostdin",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=32x18:r=2:d=1",
        "-an",
        "-threads",
        "1",
        "-c:v",
        "libvpx",
        "-f",
        "webm",
        join(cwd, "example.webm"),
      ]);
    });
    await item("example.webm").click();
    const video = () =>
      inPreview(
        app.page,
        "example.webm",
        '(() => { const node = document.querySelector("video[controls]"); return node && [node.videoWidth, node.videoHeight, node.paused, node.autoplay]; })()',
      );
    await expect.poll(() => previews(app.page)).toEqual(["example.webm"]);
    await expect.poll(video).toEqual([32, 18, true, false]);
    await back();
    await expect.poll(() => previews(app.page)).toEqual([]);
    expect(await app.quit()).toBe(0);
  });
}

test("a binary preview reports deletion and recovers after replacement across page boundaries", async ({ launch }) => {
  const block = Buffer.alloc(140 * 1024);
  block.write("Initial data", 0);
  block.write("Last chunk", block.length - 16);
  const { app, cwd, files, item } = await open(launch, (cwd) => writeFileSync(join(cwd, "large.bin"), block));
  await item("large.bin").click();
  const bytes = files.getByRole("document", { name: "Bytes of large.bin" });
  await expect(bytes).toContainText("Initial data");
  expect(await bytes.locator("[data-row]").count()).toBeLessThan(200);
  await bytes.evaluate((node) => node.scrollTo({ top: node.scrollHeight }));
  await expect(bytes).toContainText("Last chunk");
  const path = join(cwd, "large.bin");
  unlinkSync(path);
  await expect(files.getByRole("alert")).toContainText("large.bin");
  writeFileSync(path, Buffer.from("Repaired\x00"));
  await expect(bytes).toContainText("Repaired");
  await expect(files.getByRole("alert")).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("Save file and Download never overwrite a previous copy and cannot copy a symlink outside the workspace", async ({
  launch,
}) => {
  const data = Buffer.from([8, 0, 3, 10, 0, 64]);
  const { app, cwd, files, item, back, home } = await open(launch, (cwd) =>
    writeFileSync(join(cwd, "example.bin"), data),
  );
  const folder = join(home, "Downloads");
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "example.bin"), "previous");
  await item("example.bin").click();
  const save = files.getByRole("button", { name: "Save file", exact: true });
  await expect(save).toBeVisible();
  await save.click();
  const copies = () =>
    readdirSync(folder)
      .filter((name) => name.endsWith(".bin"))
      .sort();
  await expect.poll(copies).toEqual(["example-2.bin", "example.bin"]);
  expect(readFileSync(join(folder, "example-2.bin"))).toEqual(data);
  await back();
  await item("example.bin").click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Download", exact: true }).click();
  await expect.poll(copies).toEqual(["example-2.bin", "example-3.bin", "example.bin"]);
  expect(readFileSync(join(folder, "example-3.bin"))).toEqual(data);
  expect(readFileSync(join(folder, "example.bin"), "utf8")).toBe("previous");
  const deny = async (path: string) =>
    app.page.evaluate(async (file) => {
      const command = (
        window as unknown as { __TAURI_INTERNALS__: { invoke: (name: string, args: unknown) => Promise<unknown> } }
      ).__TAURI_INTERNALS__;
      return command.invoke("preview_save", { id: "local", path: file }).then(
        () => "saved",
        (reason) => String(reason),
      );
    }, path);
  await expect(deny("../Downloads/example.bin")).resolves.toContain("outside the session's folder");
  if (process.platform !== "win32") {
    symlinkSync(join(folder, "example.bin"), join(cwd, "outside.bin"));
    await expect(deny("outside.bin")).resolves.toContain("outside the session's folder");
  }
  expect(copies()).toHaveLength(3);
  expect(await app.quit()).toBe(0);
});

test("the explorer stays readable in both system themes after a live switch", async ({ launch }) => {
  const { app, item } = await open(launch, (cwd) => writeFileSync(join(cwd, "notes.md"), "# Sample"));
  const row = item("notes.md");
  await expect(row).toBeVisible();
  for (const scheme of ["light", "dark", "light"] as const) {
    await paintedTheme(app.page, scheme);
    const contrast = async () => {
      const [box, at] = [(await row.boundingBox())!, await painted(app.page)];
      const luminance = (color: readonly number[]) => {
        const [r, g, b] = color
          .map((value) => value / 255)
          .map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
        return r! * 0.2126 + g! * 0.7152 + b! * 0.0722;
      };
      const background = luminance(at(box.x + box.width - 60, box.y + 3));
      // The letters: what stands out most from the empty end of the row.
      let most = 1;
      for (let x = box.x + 24; x < box.x + 90; x += 0.5)
        for (let y = box.y + 6; y < box.y + box.height - 6; y += 0.5) {
          const letter = luminance(at(x, y));
          most = Math.max(most, (Math.max(background, letter) + 0.05) / (Math.min(background, letter) + 0.05));
        }
      return most;
    };
    await expect.poll(contrast, { ...LOOKING, message: scheme }).toBeGreaterThanOrEqual(4.5);
  }
  expect(await app.quit()).toBe(0);
});

test("file search, refresh, folder controls and the resizable explorer work without remounting an editor", async ({
  launch,
}) => {
  const { app, cwd, files, item, back } = await open(launch, (cwd) => {
    mkdirSync(join(cwd, "docs"));
    writeFileSync(join(cwd, "docs", "guide.md"), "## Guide\n");
    writeFileSync(join(cwd, "notes.md"), "# Notes\n");
  });
  const refresh = files.getByRole("button", { name: "Refresh workspace files" });
  const search = files.getByRole("searchbox", { name: "Search repo files" });
  await expect(refresh).toBeVisible();
  await expect(search).toHaveAttribute("placeholder", "Search files");
  expect((await item("notes.md").boundingBox())!.height).toBe(24);
  await files.getByRole("button", { name: "Expand all folders" }).click();
  await expect(item("guide.md")).toBeVisible();
  await files.getByRole("button", { name: "Collapse all folders" }).click();
  await expect(item("guide.md")).toHaveCount(0);
  await search.fill("docs guide");
  await expect(item("guide.md")).toBeVisible();
  await expect(item("notes.md")).toHaveCount(0);
  await search.press("Escape");
  await expect(search).toHaveValue("");
  await expect(item("notes.md")).toBeVisible();
  await item("notes.md").click();
  const splitter = files.getByRole("separator", { name: "Resize file explorer" });
  await expect(splitter).toBeVisible();
  const editor = files.locator(EDITOR);
  await expect(editor).toContainText("# Notes");
  const original = await files.getByTestId("file").getAttribute("data-editor");
  await expect(files.getByTestId("file")).toHaveAttribute("data-wrap", "true");
  await files.getByRole("button", { name: "Disable word wrap" }).click();
  await expect(files.getByTestId("file")).toHaveAttribute("data-wrap", "false");
  await item("notes.md").click({ button: "right" });
  for (const name of ["Open in new tab", "Open preview", "Copy path", "Copy mention", "Add to chat"])
    await expect(app.page.getByRole("menuitem", { name, exact: true })).toBeVisible();
  await app.page.keyboard.press("Escape");
  await splitter.press("Home");
  await expect(splitter).toHaveAttribute("aria-valuenow", "160");
  await splitter.press("End");
  await expect(splitter).toHaveAttribute("aria-valuenow", (await splitter.getAttribute("aria-valuemax"))!);
  writeFileSync(join(cwd, "other.txt"), "Additional file\n");
  await refresh.click();
  await expect(item("other.txt")).toBeVisible();
  await files.getByRole("button", { name: "Hide file explorer" }).click();
  await expect(splitter).toHaveCount(0);
  expect(await files.getByTestId("file").getAttribute("data-editor")).toBe(original);
  await back();
  await item("notes.md").click();
  await expect(files.getByRole("button", { name: "Show file explorer" })).toBeVisible();
  await expect(files.getByTestId("file")).toHaveAttribute("data-wrap", "false");
  await files.getByRole("button", { name: "Enable word wrap" }).click();
  await expect(files.getByTestId("file")).toHaveAttribute("data-wrap", "true");
  await files.getByRole("button", { name: "Show file explorer" }).click();
  await expect(splitter).toBeVisible();
  expect(await app.quit()).toBe(0);
});

test("the tree shows Git status and breadcrumbs, Markdown search and source, and TSV columns", async ({ launch }) => {
  const { app, files, item } = await open(launch, (cwd) => {
    mkdirSync(join(cwd, "guide"));
    writeFileSync(join(cwd, "guide", "notes.md"), "# Needle\n\nAnother **needle**.\n");
    writeFileSync(join(cwd, "table.tsv"), "word\tcount\nNeedle\t2\n");
  });
  await item("guide").click();
  await expect(item("notes.md").getByTitle("Untracked")).toBeVisible();
  await item("notes.md").click();
  const path = files.getByRole("navigation");
  await expect(path).toContainText("guide");
  await expect(path).toContainText("notes.md");
  await files.getByRole("button", { name: "Show rendered Markdown" }).click();
  await files.getByRole("heading", { name: "Needle" }).click();
  await app.page.keyboard.press("ControlOrMeta+f");
  const field = files.getByRole("textbox", { name: "Find in preview" });
  await expect(field).toBeFocused();
  await field.fill("needle");
  await expect(files).toContainText("1 of 2");
  await field.press("Enter");
  await expect(files).toContainText("2 of 2");
  await field.press("Escape");
  await files.getByRole("button", { name: "Show markdown source" }).click();
  const source = files.locator(EDITOR);
  await expect(source).toContainText("Another **needle**.");
  await source.press("ControlOrMeta+f");
  const search = files.getByRole("textbox", { name: "Find", exact: true });
  await search.pressSequentially("needle");
  const file = files.getByTestId("file");
  await expect(file).toHaveAttribute("data-matches", "2");
  await search.press("Enter");
  await expect(file).toHaveAttribute("data-match", "Needle");
  await search.press("Enter");
  await expect(file).toHaveAttribute("data-match", "needle");
  await search.press("Escape");
  await files.getByRole("button", { name: "Back to the files" }).click();
  await item("table.tsv").click();
  await expect(files.getByRole("columnheader", { name: "count" })).toBeVisible();
  await expect(files.getByRole("gridcell", { name: "Needle" })).toBeVisible();
  expect(await app.quit()).toBe(0);
});

test("OTF and WOFF previews use the selected font", async ({ launch }) => {
  const { app, files, item, back } = await open(launch, (cwd) => {
    const katex = join(import.meta.dirname, "../node_modules/katex");
    copyFileSync(join(katex, "src/fonts/lib/Extra.otf"), join(cwd, "sample.otf"));
    copyFileSync(join(katex, "dist/fonts/KaTeX_Main-Regular.woff"), join(cwd, "sample.woff"));
  });
  const inks = [];
  for (const name of ["sample.otf", "sample.woff"]) {
    await item(name).click();
    const heading = files.getByRole("heading", { name: "Font preview" });
    await expect(heading).toBeVisible();
    // Each file sets the same line in letters of its own, which leave ink of their own.
    const [color, box] = [await painted(app.page), (await heading.boundingBox())!];
    let ink = 0;
    for (let y = box.y; y < box.y + box.height; y++)
      for (let x = box.x; x < box.x + box.width; x++) ink += Math.abs(color(x, y)[0]! - color(box.x, box.y)[0]!);
    inks.push(ink);
    await back();
    await expect(heading).toHaveCount(0);
  }
  expect(Math.min(...inks)).toBeGreaterThan(1000);
  expect(inks[0]).not.toBe(inks[1]);
  expect(await app.quit()).toBe(0);
});
