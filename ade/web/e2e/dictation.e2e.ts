import { expect, newHome, seedIndex, test } from "./app";

test("dictation shows the live pill and fills the composer on macOS, and hides the mic elsewhere", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "dictate", title: "Voice", cwd: home, updated: 1, command: [] }]);
  const { page } = await launch(
    home,
    process.platform === "darwin" ? { ADE_FAKE_DICTATION: "hello from dictation" } : undefined,
  );
  const composer = page.getByLabel("Composer");
  const draft = composer.getByPlaceholder("Ask anything.", { exact: false });
  const mic = composer.getByRole("button", { name: "Dictate", exact: true });
  if (process.platform !== "darwin") {
    await expect(mic).toHaveCount(0);
    return;
  }
  await expect(mic).toBeVisible();
  await mic.click();
  const pill = composer.getByRole("status", { name: "Dictation" });
  await expect(pill).toBeVisible();
  await expect(pill.getByLabel("Audio level")).toBeVisible();
  await expect(pill).toContainText("hello from");
  await composer.getByRole("button", { name: "Stop dictation", exact: true }).click();
  await expect(pill).toHaveCount(0);
  await expect(draft).toHaveValue("hello from dictation ");
});
