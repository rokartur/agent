import type { Locator, Page } from "@playwright/test";
import { existsSync, mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chat, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";
import { systemDrop } from "./system-drop";

const prompt = "Choose fruit and packaging.";
const fruit = {
  header: "Fruit",
  question: "Which varieties?",
  multiSelect: true,
  options: [
    { label: "Pears", description: "Orchard A" },
    { label: "Apples", description: "Orchard B" },
  ],
};
const packaging = {
  header: "Packaging",
  question: "How should we ship them?",
  options: [
    { label: "Boxes", description: "Cardboard" },
    { label: "Crates", description: "Wood" },
  ],
};
const submitAnswer = (form: Locator) => form.getByRole("button", { name: /^Submit answers?$/ });
const fileInput = (form: Locator) => form.locator('input[type="file"]');
const card = (form: Locator, name: string) => form.locator('[data-slot="attachment"]').filter({ hasText: name });
const own = (form: Locator) => form.getByRole("textbox", { name: "Your own answer" });

function answerFiles(shared: Shared, session: string) {
  const dir = join(shared.home, ".agents", "sessions", session, "answers");
  return existsSync(dir) ? readdirSync(dir).map((entry) => join(dir, entry)) : [];
}

async function ask(shared: Shared, page: Page, second = false) {
  const tool = { id: "fruit", name: "AskUserQuestion", input: { questions: second ? [fruit, packaging] : [fruit] } };
  shared.model.replies.push({ tool }, { text: "Answer confirmed." });
  await submit(page, prompt);
  const form = chat(page).getByRole("region", { name: "Question from the agent" });
  await expect(form).toBeVisible();
  await expect(form.getByRole("button", { name: "Attach files to answer" })).toBeVisible();
  return form;
}

test("CHAT-37: dropping an attachment alone is sufficient and a dismissed upload leaves nothing on the host", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const form = await ask(shared, page);
  const name = "dropped-fruit.txt";
  const folder = mkdtempSync(join(tmpdir(), "ade-drop-"));
  writeFileSync(join(folder, name), "the orchard");
  const box = (await form.boundingBox())!;
  await systemDrop({ page }, { x: box.x + box.width / 2, y: box.y + box.height / 2 }, [join(folder, name)]);
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await expect(own(form)).toHaveValue("");
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(1);
  await form.getByRole("button", { name: "Remove " + name }).click();
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(0);
  await fileInput(form).setInputFiles({
    name: "pear-list.md",
    mimeType: "text/plain",
    buffer: Buffer.from("ship pears"),
  });
  await expect(card(form, "pear-list.md")).toHaveAttribute("data-state", "done");
  await submitAnswer(form).click();
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(shared.model.received(name)).toBe(false);
  expect(shared.model.received("[File: pear-list.md]")).toBe(true);
  expect(answerFiles(shared, server.session)).toHaveLength(1);
});
