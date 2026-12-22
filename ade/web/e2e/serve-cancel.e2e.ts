import { chat, input, openSource, submit } from "./serve-command-fixture";
import { test, expect, transcriptOf } from "./serve-fixture";
import { invoke } from "./app";

test("CHAT-20: Escape stops the parent and its delegated foreground agent", async ({ shared }) => {
  const { page, id } = await openSource(shared);
  const task = "Count the trees on hill 385.";
  let release!: () => void;
  let closed = false;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  shared.model.scriptChild(task, {
    text: "Counting.",
    wait,
    afterWait: "Result.",
    onClose: () => {
      closed = true;
    },
  });
  shared.model.replies.push({
    tool: { id: "delegate", name: "Agent", input: { prompt: task, description: "Count trees" } },
  });
  try {
    await submit(page, "Survey the hill.");
    await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
    await expect.poll(() => shared.model.requests.length).toBe(3);
    await expect(invoke(page, "force_stop_turn", { id })).rejects.toThrow(/Only a local ACP or Codex/);
    expect(closed).toBe(false);
    await input(page).press("Escape");
    await expect.poll(() => closed).toBe(true);
    await expect
      .poll(async () => (await transcriptOf(page, id)).records.findLast((r) => r.event.type === "turn_end")?.event)
      .toMatchObject({ stop_reason: "cancelled" });
    await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);
  } finally {
    release();
  }
});
