import { readdirSync } from "node:fs";
import { join } from "node:path";
import { openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("AUTO-01: a model cannot set delegate_task permissions", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  shared.model.replies.push(
    {
      tool: {
        id: "invalid-mode",
        name: "delegate_task",
        input: { title: "Test", task: "Report", mode: "full-access" },
      },
    },
    { text: "Permission change rejected." },
  );
  await submit(page, "Check the task parameters.");
  await expect(replies(page).last()).toContainText("Permission change rejected.");
  expect(shared.model.received("only the parameters its schema lists")).toBe(true);
  expect(readdirSync(join(shared.home, ".agents", "serve")).filter((name) => name.endsWith(".sock"))).toEqual([
    server.pid + ".sock",
  ]);
});
