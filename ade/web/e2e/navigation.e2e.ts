import { expect, newHome, readIndex, test } from "./app";

test("the projectless workspace follows the desktop window and switches to an overlay below 768 px", async ({
  launch,
}) => {
  const app = await launch(newHome());
  const { page } = app;
  const sidebar = page.getByRole("complementary", { name: "Sessions" });
  const start = page.getByRole("button", { name: "Start without a project" });
  await expect(start).toBeVisible();
  await expect(sidebar.getByRole("button", { name: "New thread", exact: true })).toBeDisabled();
  await expect(sidebar.getByRole("button", { name: "Go back" })).toBeDisabled();
  const cdp = await page.context().newCDPSession(page);
  const size = (width: number) =>
    cdp.send("Emulation.setDeviceMetricsOverride", { width, height: 780, deviceScaleFactor: 2, mobile: false });
  await size(1100);
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(257);
  await expect(page.getByRole("heading", { name: "What should we work on?" })).toBeVisible();
  const center = await page.getByRole("heading", { name: "What should we work on?" }).boundingBox();
  expect(center!.x + center!.width / 2).toBeCloseTo(678.5, 1);
  expect(center!.y).toBe(360);
  expect((await start.boundingBox())?.y).toBe(444);
  const rail = page.getByRole("button", { name: "Resize Sidebar" });
  await rail.hover();
  await page.mouse.down();
  await page.mouse.move(332, 320, { steps: 6 });
  await page.mouse.up();
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(333);
  await rail.dblclick();
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(257);
  await size(720);
  await expect(sidebar).toBeHidden();
  await page.getByRole("button", { name: "Toggle main sidebar" }).click();
  await expect(sidebar).toBeVisible();
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(708);
  await page.mouse.click(714, 360);
  await expect(sidebar).toBeHidden();
  await page.getByRole("button", { name: "Toggle main sidebar" }).click();
  await expect(sidebar).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sidebar).toBeHidden();
  await expect(page.getByRole("button", { name: "Toggle main sidebar" })).toBeFocused();
  await expect(start).toBeVisible();
  await app.quit();
});

test("back and forward preserve an unsent draft and choosing another thread drops only the forward path", async ({
  launch,
}) => {
  const home = newHome();
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await page.getByRole("button", { name: "Start without a project" }).click();
  const msg = chat.getByRole("textbox", { name: "Message", exact: true });
  await msg.fill("keep through navigation");
  const one = await chat.getAttribute("data-thread");
  const create = page.getByRole("button", { name: "New thread", exact: true });
  await create.click();
  await expect(chat).not.toHaveAttribute("data-thread", one!);
  const two = await chat.getAttribute("data-thread");
  await page.getByRole("button", { name: "Go back" }).click();
  await expect(chat).toHaveAttribute("data-thread", one!);
  await expect(msg).toHaveValue("keep through navigation");
  await page.getByRole("button", { name: "Go forward" }).click();
  await expect(chat).toHaveAttribute("data-thread", two!);
  await page.keyboard.press("ControlOrMeta+[");
  await expect(chat).toHaveAttribute("data-thread", one!);
  await expect(msg).toHaveValue("keep through navigation");
  await page.keyboard.press("ControlOrMeta+]");
  await expect(chat).toHaveAttribute("data-thread", two!);
  await page.getByRole("button", { name: "Go back" }).click();
  await create.click();
  await expect(page.getByRole("button", { name: "Go forward" })).toBeDisabled();
  await expect
    .poll(
      () =>
        new Set(
          readIndex(home)
            .filter((r) => r.id)
            .map((r) => r.id),
        ).size,
    )
    .toBe(3);
  await app.quit();
});

test("a blank scratch session is not listed as a conversation until it has content", async ({ launch }) => {
  const app = await launch(newHome());
  const { page } = app;
  const sidebar = page.getByRole("complementary", { name: "Sessions" });
  await page.getByRole("button", { name: "Start without a project" }).click();
  await expect(page.getByTestId("chat")).toBeVisible();
  await expect(sidebar.getByText("No threads yet", { exact: true })).toBeVisible();
  const origin = await page.getByTestId("chat").getAttribute("data-thread");
  await page.getByRole("textbox", { name: "Message", exact: true }).fill("Do not lose this draft");
  await sidebar.getByRole("button", { name: "New thread", exact: true }).click();
  await expect(sidebar.getByText("New session", { exact: true })).toHaveCount(1);
  await sidebar.getByRole("button", { name: "Go back" }).click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", origin!);
  await expect(page.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("Do not lose this draft");
  await app.quit();
});

test("choosing a history entry in the narrow drawer returns to the composer", async ({ launch }) => {
  const app = await launch(newHome());
  const { page } = app;
  const chat = page.getByTestId("chat");
  const message = chat.getByRole("textbox", { name: "Message", exact: true });
  await page.getByRole("button", { name: "Start without a project" }).click();
  await message.fill("previous draft");
  await page.getByRole("button", { name: "New thread", exact: true }).click();
  await expect(message).toHaveValue("");
  await message.fill("next draft");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 720,
    height: 620,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const drawer = page.getByRole("dialog", { name: "Threads" });
  for (const [name, draft] of [
    ["Go back", "previous draft"],
    ["Go forward", "next draft"],
  ]) {
    await page.getByRole("button", { name: "Toggle main sidebar" }).click();
    await drawer.getByRole("button", { name }).click();
    await expect(drawer).toBeHidden();
    await expect(message).toHaveValue(draft);
    await expect(message).toBeFocused();
  }
  await app.quit();
});
