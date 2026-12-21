import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test, type Launch } from "./app";

import { sample } from "./pdf-fixture";

async function setup(launch: Launch, prepare: (path: string) => void) {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], {
    cwd,
    env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
  });
  const path = join(cwd, "paper.pdf");
  prepare(path);
  seedIndex(home, [{ id: "pdf", title: "PDF", cwd, updated: 1, command: [] }]);
  const app = await launch(home, {}, { inheritEnv: false });
  const { page } = app;
  const external: string[] = [];
  page.on("request", (request) => {
    if (new URL(request.url()).hostname === "example.invalid") external.push(request.method());
  });
  await page.locator('[data-tab="files"]').click();
  const files = page.getByTestId("files");
  const open = () => files.getByRole("treeitem", { name: /paper\.pdf/ }).click();
  const back = () => files.getByRole("button", { name: "Back to the files" }).click();
  await open();
  return { app, page, files, home, path, open, back, external };
}

test("a local PDF renders, finds distant pages, zooms and returns without loading a link", async ({ launch }) => {
  const { app, page, files, open, back, external } = await setup(launch, (path) => writeFileSync(path, sample(80)));
  const pdf = files.getByRole("region", { name: "paper.pdf" });
  await expect(pdf).toBeVisible();
  await expect(files.locator("iframe, object, embed")).toHaveCount(0);
  await expect(pdf.getByText("Sample page 1", { exact: true })).toBeVisible();
  const first = pdf.locator('canvas[aria-label="Page 1"]');
  await expect
    .poll(() =>
      first.evaluate((node: HTMLCanvasElement) => {
        const context = node.getContext("2d");
        return context?.getImageData((node.width * 50) / 310, (node.height * 325) / 400, 1, 1).data[0];
      }),
    )
    .toBeCloseTo(128, -1);
  expect(await pdf.locator("canvas").count()).toBeLessThan(12);
  await expect(files.getByRole("button", { name: "Previous page" })).toBeDisabled();
  await files.getByRole("button", { name: "Next page" }).click();
  await expect(files).toContainText("2 / 80 pages");
  const width = () => pdf.locator('canvas[aria-label="Page 2"]').evaluate((node) => node.clientWidth);
  const fit = await width();
  await files.getByRole("button", { name: "Zoom in" }).click();
  await expect.poll(width).toBeGreaterThan(fit);
  await files.getByRole("button", { name: "Fit width" }).click();
  await expect.poll(width).toBe(fit);
  await pdf.focus();
  await page.keyboard.press("ControlOrMeta+f");
  const field = files.getByRole("searchbox", { name: "Find in PDF" });
  await expect(field).toBeFocused();
  await field.fill("needle");
  await expect(files.getByRole("search")).toContainText("1/2");
  const search = files.getByRole("search", { name: "Find in PDF" });
  await expect(search).toHaveCSS("height", "36px");
  const controls = await search.boundingBox();
  const viewport = await pdf.boundingBox();
  expect(controls!.x).toBeGreaterThanOrEqual(viewport!.x);
  expect(controls!.x + controls!.width).toBeLessThanOrEqual(viewport!.x + viewport!.width);
  await field.press("Enter");
  await expect(pdf.getByText("Needle page 79", { exact: true })).toBeVisible();
  await expect(files.getByRole("search")).toContainText("2/2");
  await field.press("Shift+Enter");
  await expect(files).toContainText("2 / 80 pages");
  await field.press("Escape");
  await expect(pdf).toBeFocused();
  await page.keyboard.press("ControlOrMeta+f");
  await field.fill("needle");
  await expect(search.getByRole("status")).toHaveText("1/2");
  await search.getByRole("button", { name: "Next matching page" }).click();
  await expect(search.getByRole("status")).toHaveText("2/2");
  await search.getByRole("button", { name: "Close find" }).click();
  await expect(pdf).toBeFocused();
  await files.getByRole("button", { name: "Previous page" }).click();
  await expect(files).toContainText("78 / 80 pages");
  await back();
  await open();
  await expect(files).toContainText("78 / 80 pages");
  expect(external).toEqual([]);
  expect(await app.quit()).toBe(0);
});

test("pinching a PDF keeps the same point on the page and leaves the application zoom alone", async ({ launch }) => {
  const { app, files, external } = await setup(launch, (path) => writeFileSync(path, sample(80)));
  const viewport = files.locator('[aria-label="paper.pdf"][tabindex="0"]');
  const page = viewport.locator('canvas[aria-label="Page 1"]');
  await expect(page).toBeVisible();
  const before = await page.boundingBox();
  const event = await viewport.evaluate((host, box) => {
    const zoom = new WheelEvent("wheel", {
      ctrlKey: true,
      cancelable: true,
      bubbles: true,
      deltaY: -25,
      clientX: box.x + box.width / 2,
      clientY: box.y + box.height / 2,
    });
    return host.dispatchEvent(zoom);
  }, before!);
  expect(event).toBe(false);
  await expect.poll(async () => (await page.boundingBox())?.width).toBeGreaterThan(before!.width);
  const after = (await page.boundingBox())!;
  expect(Math.abs(after.y + after.height / 2 - (before!.y + before!.height / 2))).toBeLessThan(3);
  expect(Math.abs(after.x + after.width / 2 - (before!.x + before!.width / 2))).toBeLessThan(3);
  expect(external).toEqual([]);
  expect(await app.quit()).toBe(0);
});

test("refusing a corrupt or excessively long PDF leaves it untouched and accepts a repaired file", async ({
  launch,
}) => {
  const { app, files, path } = await setup(launch, (path) => writeFileSync(path, "Invalid PDF"));
  await expect(files.getByRole("alert")).toContainText("Could not read this PDF");
  expect(readFileSync(path, "utf8")).toBe("Invalid PDF");
  const tooMany = sample(2001);
  writeFileSync(path, tooMany);
  await expect(files.getByRole("alert")).toContainText("2,000 pages");
  expect(readFileSync(path, "utf8")).toBe(tooMany);
  writeFileSync(path, sample(1));
  await expect(files.getByText("Sample page 1", { exact: true })).toBeVisible();
  expect(await app.quit()).toBe(0);
});

// Generate only a document owned by this test. Ghostscript is optional, never used by the app.
if (process.env.ADE_TEST_GS) {
  test("a protected PDF can be closed while locked, retried and unlocked without retaining the password", async ({
    launch,
  }) => {
    const password = "Synthetic-ADE-pdf";
    const { app, files, page, open, back } = await setup(launch, (path) => {
      execFileSync(
        process.env.ADE_TEST_GS!,
        [
          "-q",
          "-dBATCH",
          "-dNOPAUSE",
          "-dSAFER",
          "-sDEVICE=pdfwrite",
          "-dCompatibilityLevel=1.7",
          "-sOwnerPassword=Synthetic-ADE-owner",
          "-sUserPassword=" + password,
          "-sOutputFile=" + path,
          "-",
        ],
        { input: sample(2) },
      );
    });
    const field = files.getByLabel("File password");
    await expect(field).toHaveAttribute("type", "password");
    await back();
    await open();
    await field.fill("Deliberately incorrect");
    await field.press("Enter");
    await expect(files.getByRole("alert")).toContainText("Incorrect password");
    await expect(field).toHaveValue("");
    await field.fill(password);
    await files.getByRole("button", { name: "Unlock" }).click();
    await expect(files.getByText("Sample page 1", { exact: true })).toBeVisible();
    await back();
    await open();
    await expect(field).toHaveValue("");
    const saved = await page.evaluate((secret) => {
      return [localStorage, sessionStorage].some((storage) =>
        Object.values(storage).some((value) => String(value).includes(secret)),
      );
    }, password);
    expect(saved).toBe(false);
    expect(await app.quit()).toBe(0);
  });
}
