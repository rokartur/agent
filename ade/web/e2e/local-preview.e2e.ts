import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedDocked as seedIndex, test, type Launch } from "./app";
import { bait, inPreview } from "./native";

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
