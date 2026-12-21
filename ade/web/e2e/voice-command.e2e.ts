import { expect, test } from "./serve-fixture";
import { chat, input, openSource, prompts, submit } from "./serve-command-fixture";

// The CLI command ends a take on Enter. The mic button has its own send-on-Enter gesture.
// The test controls the transcription engine. No microphone or remote provider is used.
test("/voice fills a draft on Enter, cancels on Esc or Ctrl+C and never submits a command", async ({ shared }) => {
  shared.env.ADE_FAKE_DICTATION = "voice input only";
  const { page } = await openSource(shared);
  const draft = input(page);
  const voice = chat(page).locator("[data-voice]");
  await expect(voice).toHaveAttribute("data-voice", "idle");
  for (const key of ["Escape", "Control+c", "Enter"]) {
    await submit(page, "/voice");
    await expect(voice).toHaveAttribute("data-voice", "recording");
    await expect(draft).toHaveValue("");
    await expect(draft).toBeFocused();
    await draft.press(key);
    await expect(voice).toHaveAttribute("data-voice", "idle");
    await expect(draft).toHaveValue(key === "Enter" ? "voice input only" : "");
    await expect(prompts(page)).toHaveCount(1);
    expect(shared.model.requests).toHaveLength(1);
  }
  shared.model.replies.push({ text: "Got the words." });
  await draft.press("Enter");
  await expect(prompts(page)).toHaveCount(2);
  await expect(prompts(page).last()).toHaveText(/voice input only/);
  await expect(chat(page).getByText("Got the words.")).toBeVisible();
  expect(shared.model.received("/voice")).toBe(false);
});

test("/voice preserves the command and reports denied access to the mic", async ({ shared }) => {
  shared.env.ADE_FAKE_DICTATION = "[blocked]";
  const { page } = await openSource(shared);
  await submit(page, "/voice");
  await expect(
    chat(page)
      .getByRole("alert")
      .filter({ hasText: /mic|record|voice input/i })
      .first(),
  ).toBeVisible();
  await expect(input(page)).toHaveValue("/voice");
  await expect(prompts(page)).toHaveCount(1);
  expect(shared.model.requests).toHaveLength(1);
});
