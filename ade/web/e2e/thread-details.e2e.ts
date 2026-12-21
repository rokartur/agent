import { expect, newHome, test } from "./app";

// Measured in the macOS 6517 renderer at 2x and 16 px. At 1269 the canvas is wide enough
// to leave room for the card, 32 px clearance and 640 px of conversation.
test("inline details follow the available chat area without stealing focus, the draft or space in a narrow window", async ({
  launch,
}) => {
  const app = await launch(newHome());
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  const size = (width: number, height = 780) =>
    cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
  await size(1100);
  await page.getByRole("button", { name: "Start without a project" }).click();
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Unsent idea");
  const composer = page.getByRole("form", { name: "Composer" });
  const details = page.getByRole("region", { name: "Thread details", exact: true });
  const toggle = page.getByRole("button", { name: "Toggle thread details panel" });
  for (const [w, x, width, open] of [
    [1268, 394.5, 736, false],
    [1269, 305, 640, true],
    [1300, 305, 671, true],
    [1440, 380, 736, true],
    [1600, 540, 736, true],
    [1100, 310.5, 736, false],
  ] as const) {
    await size(w);
    await expect
      .poll(
        async () => {
          const r = await composer.boundingBox();
          return r && [r.x, r.width];
        },
        { message: "Composer at " + w },
      )
      .toEqual([x, width]);
    await expect(toggle).toHaveAttribute("aria-pressed", String(open));
    if (open) {
      await expect(details).toBeVisible();
      expect(await details.boundingBox()).toMatchObject({ x: w - 292, y: 64, width: 280, height: 116 });
      await expect(details.getByRole("button", { name: "Add project script" })).toBeVisible();
    } else await expect(details).toBeHidden();
    await expect(draft).toHaveValue("Unsent idea");
    await expect(draft).toBeFocused();
  }
  await toggle.click();
  await expect(details).toBeVisible();
  expect(await details.boundingBox()).toMatchObject({ x: 808, y: 60, width: 280, height: 116 });
  await details.getByRole("button", { name: "Add project script" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(draft).toHaveValue("Unsent idea");
  await app.quit();
});
