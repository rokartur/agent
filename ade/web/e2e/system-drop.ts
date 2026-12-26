import { execFileSync, type ChildProcess } from "node:child_process";
import type { Page } from "@playwright/test";

/** Drops `paths` from the system at a point of the window: through AppKit where ADE_TEST_NATIVE_DROP names the built
 * sidebar-drop.swift, else through the page's Tauri listeners, as Chromium's synthetic drops carry no paths. */
export async function systemDrop(
  app: { page: Page; process: ChildProcess },
  position: { x: number; y: number },
  paths: string[],
) {
  const helper = process.platform === "darwin" && process.env.ADE_TEST_NATIVE_DROP;
  if (helper) {
    execFileSync(helper, [String(app.process.pid), String(position.x), String(position.y), ...paths], {
      timeout: 10000,
    });
    return;
  }
  await app.page.evaluate(
    ({ paths, position }) => {
      const event = "tauri://drag-drop";
      const bridge = window as unknown as {
        __internal_unstable_listeners_object_id__: Record<string, Record<string, { handlerId: number }>>;
        __TAURI_INTERNALS__: { runCallback: (handler: number, data: unknown) => void };
      };
      const listeners = bridge.__internal_unstable_listeners_object_id__[event] ?? {};
      const entries = Object.getOwnPropertyNames(listeners);
      if (!entries.length) throw new Error("Missing native drop listener");
      for (const id of entries) {
        bridge.__TAURI_INTERNALS__.runCallback(listeners[id]!.handlerId, {
          event,
          id: Number(id),
          payload: { paths, position: { x: position.x * devicePixelRatio, y: position.y * devicePixelRatio } },
        });
      }
    },
    { paths, position },
  );
}
