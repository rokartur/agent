import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chat, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

for (const enabled of [true, false]) {
  test("SET-39 and SET-40: background terminal alerts and OSC progress, enabled=" + enabled, async ({ shared }) => {
    const path = join(shared.home, ".agents", "settings.json");
    const settings = JSON.parse(readFileSync(path, "utf8"));
    if (enabled) delete settings.notifications;
    else settings.progress_bar = false;
    writeFileSync(path, JSON.stringify(settings));
    const { page, server } = await openSource(shared);
    const terminal = server.handshake({
      size: [120, 40],
      env: { TERM_PROGRAM: "tuni" },
      environment: "local",
      environments: ["local"],
    });
    await expect.poll(terminal.screen).not.toBe("");
    for (const focused of [true, false]) {
      terminal.send({ input: { type: "focus", focused } });
      const marker = focused ? "front-723" : "back-724";
      const file = marker + ".md";
      shared.model.replies.push(
        { tool: { name: "PushNotification", id: "push-" + marker, input: { message: "Custom " + marker } } },
        {
          tool: { name: "Write", id: "edit-" + marker, input: { file_path: join(shared.cwd, file), content: "test" } },
        },
        { text: "Done " + marker },
      );
      await submit(page, "Write a note " + marker);
      const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
      await expect(allow).toBeVisible();
      if (enabled) {
        await expect.poll(() => terminal.progress.at(-1)).toBe("3");
        if (!focused)
          await expect
            .poll(() => terminal.notifications.join("\n"))
            .toContain("Would you like to make the following edit?");
      }
      await allow.click();
      await expect(replies(page).last()).toContainText("Done " + marker);
      await expect.poll(terminal.screen).toContain("Done " + marker);
      if (enabled) await expect.poll(() => terminal.progress.at(-1)).toBe("0");
      else expect(terminal.progress).not.toContain("3");
      if (enabled && !focused) {
        await expect.poll(() => terminal.notifications).toContain("Done " + marker);
        expect(terminal.notifications).toContain("Custom " + marker);
      } else expect(terminal.notifications).toEqual([]);
    }
  });
}
