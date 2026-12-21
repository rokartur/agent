import { mkdirSync, readFileSync, readdirSync, truncateSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, newHome, seedIndex } from "./app";
import { previewDatabase } from "./database-fixture";

test("SQLite data is paged read-only and the worker exits on close, invalid input and oversized files", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = join(home, "example");
  mkdirSync(cwd);
  const bytes = await previewDatabase();
  writeFileSync(join(cwd, "orders.sqlite"), bytes);
  writeFileSync(join(cwd, "broken.db"), "This is not a database");
  writeFileSync(join(cwd, "large.sqlite3"), bytes);
  truncateSync(join(cwd, "large.sqlite3"), 50 * 1024 * 1024 + 1);
  seedIndex(home, [{ id: "sample", title: "Data", cwd, updated: 1, command: [] }]);
  const app = await launch(home, {}, { inheritEnv: false });
  const { page } = app;
  const workers = () => page.workers().filter((w) => w.url().includes("file-database.worker")).length;
  const issues: string[] = [];
  page.on("pageerror", (error) => issues.push(error.name));
  // Capture the entire context including worker fetches and redirects.
  // Tauri on Windows uses local HTTP origins for its own assets and IPC.
  await page.context().route(/^https?:\/\//i, (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "tauri.localhost" || url.hostname === "ipc.localhost") return route.continue();
    issues.push("network request");
    return route.abort();
  });
  await page.context().routeWebSocket(/.*/, (socket) => {
    issues.push("socket");
    return socket.close();
  });
  await page.locator('[data-tab="files"]').click();
  const files = page.getByTestId("files");
  const open = (name: string) => files.getByRole("treeitem").filter({ hasText: name }).click();
  const back = files.getByRole("button", { name: "Back to the files" });
  expect(workers()).toBe(0);
  await open("orders.sqlite");
  const orders = files.getByRole("table", { name: "orders.sqlite: orders" });
  await expect(orders).toBeVisible();
  await expect.poll(workers).toBe(1);
  await expect(orders.getByRole("columnheader", { name: "doubled" })).toBeVisible();
  await expect(orders.getByRole("row")).toHaveCount(51);
  await expect(orders.getByText("[blob: 1 byte]", { exact: true })).toBeVisible();
  await expect(orders.getByText('<img src="https://example.invalid/never-fetch">', { exact: true })).toBeVisible();
  await expect(orders.locator("a,img,script,iframe")).toHaveCount(0);
  await expect(files.getByText("1–50 of 53", { exact: true })).toBeVisible();
  await expect(files.getByRole("button", { name: "Previous rows" })).toBeDisabled();
  await files.getByRole("button", { name: "Next rows" }).click();
  await expect(orders.getByText("Example 53", { exact: true })).toBeVisible();
  await expect(orders.getByRole("row")).toHaveCount(4);
  await expect(files.getByRole("button", { name: "Next rows" })).toBeDisabled();
  await files.getByRole("combobox", { name: "Table" }).click();
  await page.getByRole("option", { name: "stock (1 row)" }).click();
  await expect(
    files.getByRole("table", { name: "orders.sqlite: stock" }).getByRole("cell", { name: "7", exact: true }),
  ).toBeVisible();
  await expect(files.locator('[contenteditable="true"]')).toHaveCount(0);
  await back.click();
  await expect.poll(workers).toBe(0);
  await open("broken.db");
  await expect(files.getByRole("alert")).toContainText("SQLite");
  await expect.poll(workers).toBe(0);
  await files.getByRole("button", { name: "Show bytes" }).click();
  await expect(files.getByRole("document", { name: "Bytes of broken.db" })).toContainText("00000000");
  await back.click();
  await open("large.sqlite3");
  await expect(files.getByRole("alert")).toContainText("50 MiB");
  expect(workers()).toBe(0);
  expect(issues).toEqual([]);
  expect(await app.quit()).toBe(0);
  expect(readFileSync(join(cwd, "orders.sqlite"))).toEqual(Buffer.from(bytes));
  expect(readdirSync(cwd).sort()).toEqual(["broken.db", "large.sqlite3", "orders.sqlite"]);
});
