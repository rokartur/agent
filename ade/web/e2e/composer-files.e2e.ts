import { readFileSync, statSync } from "node:fs";
import { session, lastRecord } from "./sidebar-helpers";
import { invoke, expect, newHome, readSession, seedIndex, test } from "./app";
// A solid green square encoded with libheif.
const buffer = Buffer.from(
  "AAAAGGZ0eXBoZWl4AAAAAG1pZjFoZWl4AAABZ21ldGEAAAAAAAAAIWhkbHIAAAAAAAAAAHBpY3QAAAAAAAAAAAAAAAAAAAAAImlsb2MAAAAAREAAAQABAAAAAAGHAAEAAAAAAAAAMAAAACNpaW5mAAAAAAABAAAAFWluZmUCAAAAAAEAAGh2YzEAAAAADnBpdG0AAAAAAAEAAADnaXBycAAAAMhpcGNvAAAAdGh2Y0MBBAgAAACZuAAAAAAe8AD8/fz8AAAPA2AAAQAXQAEMAf//BAgAAAMAmbgAAAMAAB66AkBhAAEAKUIBAQQIAAADAJm4AAADAAAeoCCBBFKW6q6a5uAhoMCAAAAMgAAAAwCEYgABAAZEAcFzwYkAAAAUaXNwZQAAAAAAAABAAAAAQAAAAChjbGFwAAAADAAAAAEAAAAIAAAAAf///8wAAAAC////yAAAAAIAAAAQcGl4aQAAAAADDAwMAAAAF2lwbWEAAAAAAAAAAQABBIECBIMAAAA4bWRhdAAAACwoAa8TIWZSQPUnbc//7/HJ/+joof+VnZYWdyugvduMKgkolMEix+KJQlw/sA==",
  "base64",
);

function fixture() {
  const home = newHome();
  seedIndex(home, [{ id: "t", title: "T", cwd: home, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  return home;
}
function files(home: string) {
  return (
    readSession(home, "t")
      .map((record) => record.event as { type: string; attachments?: string[] })
      .find((e) => e.type === "user")?.attachments ?? []
  );
}
test("CHAT-30: HEIC and HEIF become JPEGs before the prompt reaches the agent", async ({ launch }) => {
  const home = fixture();
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  await chat.locator('input[type="file"]').setInputFiles([
    { name: "a.HEIC", mimeType: "image/heic", buffer },
    { name: "b.heif", mimeType: "application/octet-stream", buffer },
  ]);
  await expect(chat.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(2, { timeout: 15000 });
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("read photos");
  await composer.press("Enter");
  await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  for (const name of ["a.jpg", "b.jpg"]) {
    await expect(chat.getByRole("img", { name })).toHaveAttribute("src", /^data:image\/jpeg;base64,/);
    const path = files(home).find((path) => path.endsWith(name))!;
    expect(statSync(path).size).toBeGreaterThan(32);
    expect(readFileSync(path).subarray(0, 3)).toEqual(Buffer.from([255, 216, 255]));
  }
  await app.quit();
});
test("CHAT-30: a damaged HEIF blocks submission instead of silently sending the original", async ({ launch }) => {
  const home = fixture();
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  await chat
    .locator('input[type="file"]')
    .setInputFiles({ name: "broken.heif", mimeType: "image/heif", buffer: Buffer.from("broken") });
  await expect(chat.locator('[data-slot="attachment"][data-state="error"]')).toHaveCount(1);
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("read broken");
  await composer.press("Enter");
  await expect(composer).toHaveValue("read broken");
  expect(readSession(home, "t").some((record) => (record.event as { type: string }).type === "user")).toBe(false);
  await app.quit();
});
test("CHAT-30: a large file is sent in pieces, survives a restart and has no data URL", async ({ launch }) => {
  const home = fixture();
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const input = chat.locator('input[type="file"]');
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("read the archive");
  await input.evaluate((element: HTMLInputElement) => {
    const transfer = new DataTransfer();
    const file = new File([new Uint8Array(50 * 1024 * 1024), new Uint8Array([255])], "archive.bin");
    const read = file.slice.bind(file);
    file.slice = (start, end) => {
      const piece = read(start, end);
      const get = piece.arrayBuffer.bind(piece);
      if (start === 4 * 1024 * 1024) {
        piece.arrayBuffer = async () => {
          await new Promise<void>((resolve) => {
            document.documentElement.dataset.held = "yes";
            window.addEventListener("resume-upload", () => resolve(), { once: true });
          });
          return get();
        };
      }
      return piece;
    };
    transfer.items.add(file);
    element.files = transfer.files;
    element.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await expect(app.page.locator("html")).toHaveAttribute("data-held", "yes");
  await composer.press("Enter");
  await expect(composer).toHaveValue("read the archive");
  expect(readSession(home, "t").some((record) => (record.event as { type: string }).type === "user")).toBe(false);
  await app.page.evaluate(() => window.dispatchEvent(new Event("resume-upload")));
  const done = '[data-slot="attachment"][data-state="done"]';
  await expect(chat.locator(done)).toHaveCount(1, { timeout: 30000 });
  await expect.poll(() => lastRecord(home, "t")?.draft_attachments).toHaveLength(1);
  const [path] = lastRecord(home, "t")!.draft_attachments as string[];
  expect(statSync(path).size).toBe(50 * 1024 * 1024 + 1);
  expect(await invoke(app.page, "attachment_preview", { path })).toBeNull();
  await app.quit();
  const reopened = await launch(home);
  const next = reopened.page.getByTestId("chat");
  await expect(next.locator(done)).toHaveCount(1, { timeout: 30000 });
  await next.getByRole("textbox", { name: "Message" }).press("Enter");
  await expect(next.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  expect(files(home)).toEqual([path]);
  await reopened.quit();
});

test("CHAT-30: dropping HEIC on another session stores a JPEG and preserves the draft", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "a", 3), session(home, "b", 2, { draft: "keep me" })]);
  const app = await launch(home);
  const page = app.page;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  await page.locator('[data-session="b"]').evaluate((target, encoded) => {
    const data = new DataTransfer();
    data.items.add(new File([Uint8Array.fromBase64(encoded)], "camera.heic", { type: "image/heic" }));
    for (const type of ["dragenter", "dragover", "drop"])
      target.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data }));
  }, buffer.toString("base64"));
  await expect(chat).toHaveAttribute("data-thread", "b");
  await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("keep me");
  await expect(chat.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
  const [path] = lastRecord(home, "b")!.draft_attachments as string[];
  expect(path).toMatch(/camera\.jpg$/);
  expect(readFileSync(path).subarray(0, 3)).toEqual(Buffer.from([255, 216, 255]));
  await app.quit();
});
