import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("DYN-06: a plugin command submitted during a turn remains private and runs once", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "plugins", "harvest");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "plugin.json"),
    JSON.stringify({
      version: "1.0.0",
      command: [process.execPath, "harvest.cjs"],
      commands: [{ name: "harvest", description: "Inspect a basket" }],
    }),
  );
  writeFileSync(
    join(dir, "harvest.cjs"),
    `
    require("node:readline").createInterface({input:process.stdin}).on("line", (line) => {
      const {id,method,params} = JSON.parse(line);
      if (method === "command") require("node:fs").appendFileSync(require("node:path").join(__dirname,"calls"), JSON.stringify([params.name,params.args])+"\\n");
      if (id !== undefined) console.log(JSON.stringify({jsonrpc:"2.0",id,result:method==="command"?{text:"Basket checked."}:{action:"continue"}}));
    });`,
  );
  const { page, server } = await openSource(shared);
  await input(page).fill("/harv");
  await expect(page.getByRole("option", { name: /\/harvest/ })).toBeVisible();
  const marker = "pear-selection-578";
  const release = shared.model.pause({ text: "Review in progress." });
  try {
    await submit(page, "Review the orchard.");
    await expect(replies(page).last()).toContainText("Review in progress.");
    await submit(page, "/harvest api_key=ade-test-placeholder");
    await expect(chat(page).getByRole("alert")).toContainText("Do not enter credentials");
    await submit(page, "/harvest " + marker);
    await expect(dialog(page, "/harvest")).toContainText("Basket checked.");
    await expect(input(page)).toHaveValue("");
  } finally {
    release();
  }
  const panel = dialog(page, "/harvest");
  await expect(panel).toContainText("Basket checked.");
  await panel.getByRole("button", { name: "Done" }).click();
  expect(readFileSync(join(dir, "calls"), "utf8")).toBe(JSON.stringify(["harvest", marker]) + "\n");
  shared.model.replies.push({ text: "Finished." });
  await submit(page, "Finish the review.");
  await expect(replies(page).last()).toContainText("Finished.");
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received(marker)).toBe(false);
  expect(JSON.stringify(server.observer.lines)).not.toContain(marker);
  expect(readFileSync(join(shared.home, ".agents", "sessions", server.session + ".jsonl"), "utf8")).not.toContain(
    marker,
  );
});
