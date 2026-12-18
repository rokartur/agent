import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("the composer offers window snapshots on macOS and keeps the draft when dismissed", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "snapshot", title: "Snapshot", cwd: home, updated: 1, command: [] }]);
  const { page } = await launch(home);
  const draft = page.getByPlaceholder("Ask anything.", { exact: false });
  await draft.fill("Keep this draft");
  await page.getByRole("button", { name: "Add files and more" }).click();
  const item = page.getByRole("menuitem", { name: "Attach a window snapshot" });
  if (process.platform !== "darwin") {
    await expect(item).toHaveCount(0);
    return;
  }
  await item.click();
  const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
  await expect(picker).toBeVisible();
  await expect(invoke(page, "snapshot_window", { id: 0 })).rejects.toThrow(/window has closed/i);
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(draft).toHaveValue("Keep this draft");
});

// Set ADE_SNAPSHOT_FIXTURE to the picker label of a dedicated window containing the text below.
// With Accessibility granted and Screen Recording denied, select the note-only expectation explicitly.
const noteOnly = process.env.ADE_SNAPSHOT_NOTE_ONLY === "1";
const captureCase = noteOnly
  ? "capture the Studio fixture text and report its missing picture"
  : "capture the Studio fixture picture and accessibility text";
test(captureCase, async ({ launch }) => {
  const title = process.env.ADE_SNAPSHOT_FIXTURE;
  test.skip(
    process.platform !== "darwin" || !title,
    "Requires a dedicated fixture window and macOS capture permissions",
  );
  const home = newHome();
  seedIndex(home, [{ id: "snapshot", title: "Snapshot", cwd: home, updated: 1, command: [] }]);
  const { page } = await launch(home);
  await page.getByRole("button", { name: "Add files and more" }).click();
  await page.getByRole("menuitem", { name: "Attach a window snapshot" }).click();
  const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
  await picker.getByRole("button").filter({ hasText: title! }).click();
  await expect(picker).toHaveCount(0);
  for (const ext of noteOnly ? ["md"] : ["md", "png"]) {
    await expect(page.getByRole("button", { name: new RegExp(`Remove snapshot-.*\\.${ext}`) })).toBeVisible();
  }
  const blobs = join(home, ".agents", "app", "blobs");
  const files = readdirSync(blobs, { recursive: true, encoding: "utf8" });
  const note = files.find((path) => path.endsWith(".md"));
  const image = files.find((path) => path.endsWith(".png"));
  expect(readFileSync(join(blobs, note!), "utf8")).toContain("Studio snapshot verification text");
  if (noteOnly) {
    await expect(page.getByText("Attached the window note only.", { exact: false })).toBeVisible();
    expect(image).toBeUndefined();
    return;
  }
  expect(readFileSync(join(blobs, image!)).subarray(0, 8).toString("hex")).toBe("89504e470d0a1a0a");
});
