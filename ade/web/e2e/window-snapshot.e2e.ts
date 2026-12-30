// Pictures and recordings of a chosen window or device, from the composer's add menu to the draft's attachments
// (plans/ade-t3-evidence/media.md, CP-01…CP-07). The windows, devices and tools are the fakes of media-fixtures.ts.
import { expect, newHome, seedIndex, test } from "./app";
import { attached, fakeTools, removeFakeTools } from "./media-fixtures";

test.skip(process.platform === "win32", "the fake capture tools are sh scripts");
test.afterEach(removeFakeTools);

const session = (home: string) => ({
  id: "capture",
  title: "Capture",
  cwd: home,
  updated: 1,
  command: [process.env.ADE_APP!, "--fake-agent"],
});

test("VOX-12: a snapshot never enters a remote draft, it opens a separate local scratch thread", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "the modifier monitor is on macOS");
  const home = newHome(),
    tools = fakeTools();
  // Keep the session inert. No shell, network or real window ever backs this remote marker.
  seedIndex(home, [{ ...session(home), command: [...session(home).command, "--on", "test.invalid"] }]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "capture");
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "SnapShots", exact: true })
      .click();
    await settings.getByRole("combobox", { name: "Snapshot sound" }).click();
    await page.getByRole("option", { name: "Off", exact: true }).click();
    tools.file("snapshot-trigger", "");
    await settings.getByRole("switch", { name: "Enable SnapShots" }).click();
    await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1);
    await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
    await expect(chat).not.toHaveAttribute("data-thread", "capture");
    await page.getByRole("button", { name: "Go back" }).click();
    await expect(chat).toHaveAttribute("data-thread", "capture");
    await expect(attached(page, /snapshot-\d+\.(png|md)/)).toHaveCount(0);
  } finally {
    await quit();
  }
});
