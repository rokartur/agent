import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
test("BAR-13 drop a directory on the sidebar", async ({ launch }) => {
  const home = newHome(),
    folder = join(home, "A folder"),
    file = join(home, "note.txt");
  mkdirSync(folder);
  writeFileSync(file, "test");
  seedIndex(home, [{ id: "owner", title: "Owner", command: [], cwd: home, updated: 1 }]);
  const app = await launch(home);
  const page = app.page;
  try {
    const sidebar = page.getByRole("complementary", { name: "Sessions" });
    await expect(sidebar).toBeVisible();
    const position = await sidebar.evaluate((el) => {
      const bounds = el.getBoundingClientRect();
      const x = bounds.left + bounds.width / 2,
        y = bounds.bottom - 80;
      if (!el.contains(document.elementFromPoint(x, y)) || document.elementFromPoint(x, y)?.closest("[data-session]"))
        throw new Error("Missing drop target");
      return { x, y };
    });
    const helper = process.platform === "darwin" && process.env.ADE_TEST_NATIVE_DROP;
    if (helper) {
      execFileSync(helper, [String(app.process.pid), String(position.x), String(position.y), folder, file], {
        timeout: 10000,
      });
    } else {
      // Deliver the webview payload through the registered Tauri callbacks. Chromium's
      // synthetic DOM drops carry no Finder paths. The actual projects IPC stays live.
      await page.evaluate(
        ({ folder, file, position }) => {
          const event = "tauri://drag-drop";
          const bridge = window as unknown as {
            __internal_unstable_listeners_object_id__: Record<string, Record<string, { handlerId: number }>>;
            __TAURI_INTERNALS__: { runCallback: (handler: number, data: unknown) => void };
          };
          const listeners = bridge.__internal_unstable_listeners_object_id__[event] ?? {};
          const entries = Object.getOwnPropertyNames(listeners);
          if (!entries.length) throw new Error("Missing native drop listener");
          for (const id of entries) {
            const listener = listeners[id]!;
            bridge.__TAURI_INTERNALS__.runCallback(listener.handlerId, {
              event,
              id: Number(id),
              payload: {
                paths: [folder, folder, file],
                position: { x: position.x * devicePixelRatio, y: position.y * devicePixelRatio },
              },
            });
          }
        },
        { folder, file, position },
      );
    }
    await expect
      .poll(() => invoke(page, "projects"))
      .toEqual(expect.arrayContaining([expect.objectContaining({ path: folder })]));
    await expect(sidebar.getByRole("alert")).toContainText("note.txt");
  } finally {
    await app.quit();
  }
});
