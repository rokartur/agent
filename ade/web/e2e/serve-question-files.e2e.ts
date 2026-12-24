import type { Locator, Page } from "@playwright/test";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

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

// Generate an image directly in this page. Neither the system clipboard nor a real file is used.
async function pasteImage(target: Locator, name: string) {
  await target.evaluate(async (node, name) => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 2;
    const blob = await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob((data) => (data ? resolve(data) : reject())),
    );
    const transfer = new DataTransfer();
    transfer.items.add(new File([blob], name, { type: "image/png" }));
    node.dispatchEvent(new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true }));
  }, name);
}

function noCanaries(home: string, values: string[]) {
  const inspect = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) inspect(path);
      if (!entry.isFile()) continue;
      const data = readFileSync(path);
      expect(
        values.some((value) => entry.name.includes(value) || data.includes(value)),
        "No private answer data on disk",
      ).toBe(false);
    }
  };
  inspect(join(home, ".agents"));
}

test("CHAT-37: an older server explains its file limitation and can still accept an ordinary answer", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared, { legacyAnswers: true });
  const form = await ask(shared, page);
  const attach = form.getByRole("button", { name: "Attach files to answer" });
  await expect(attach).toHaveAttribute("aria-disabled", "true");
  await expect(fileInput(form)).toHaveCount(0);
  await attach.focus();
  await expect(form.getByText(/cannot receive files with an answer/)).toBeVisible();
  await own(form).fill("Asian pears");
  await submitAnswer(form).click();
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
});

test("CHAT-37: uploads are private until submission and belong to the correct question", async ({ shared }) => {
  const { page, server, relay } = await openSource(shared, { relayWindow: true });
  const form = await ask(shared, page, true);
  const name = "fruit-notes.txt";
  const photo = "packing.png";
  const document = Buffer.from("Three baskets.\n" + "s".repeat(256 * 1024) + "\nEnd of basket list.");
  await own(form).fill("Asian pears");
  await relay!.hold();
  await fileInput(form).setInputFiles({ name, buffer: document, mimeType: "text/plain" });
  await relay!.held();
  await expect(card(form, name)).toHaveAttribute("data-state", "uploading");
  await expect(form.getByRole("button", { name: "Next question" })).toBeDisabled();
  await own(form).press("Enter");
  await expect(own(form)).toHaveValue("Asian pears");
  expect(shared.model.requests).toHaveLength(2);
  await relay!.release();
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await form.getByRole("button", { name: "Next question" }).click();
  await expect(card(form, name)).toHaveCount(0);
  await own(form).fill("Half-size crates");
  await pasteImage(own(form), photo);
  await expect(card(form, photo)).toHaveAttribute("data-state", "done");
  await expect(card(form, photo).locator("img")).toHaveJSProperty("naturalWidth", 2);
  await fileInput(form).setInputFiles({
    name: "discard.txt",
    buffer: Buffer.from("unselected"),
    mimeType: "text/plain",
  });
  await expect(card(form, "discard.txt")).toHaveAttribute("data-state", "done");
  await form.getByRole("button", { name: "Remove discard.txt" }).click();
  await expect(card(form, "discard.txt")).toHaveCount(0);
  await form.getByRole("button", { name: "Previous" }).click();
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await expect(card(form, photo)).toHaveCount(0);
  await form.getByRole("button", { name: "Next question" }).click();
  await expect(card(form, photo)).toHaveAttribute("data-state", "done");
  await expect(own(form)).toHaveValue("Half-size crates");
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(0);
  expect(shared.model.received(name)).toBe(false);
  expect(JSON.stringify(server.history()).includes(name)).toBe(false);
  await capture(page, "question-files");
  await submitAnswer(form).evaluate((button) => {
    (button as HTMLButtonElement).click();
    (button as HTMLButtonElement).click();
  });
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  await expect(form).toHaveCount(0);
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received("discard.txt")).toBe(false);
  expect(shared.model.received(name)).toBe(true);
  expect(shared.model.received(photo)).toBe(true);
  const files = answerFiles(shared, server.session);
  expect(files).toHaveLength(2);
  const path = files.find((file) => file.endsWith(".txt"))!;
  const picture = files.find((file) => file.endsWith(".png"))!;
  expect(readFileSync(path).equals(document)).toBe(true);
  if (process.platform !== "win32") for (const file of files) expect(statSync(file).mode & 0o777).toBe(0o600);
  const sent = JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1));
  expect(sent.includes(JSON.stringify(path).slice(1, -1))).toBe(true);
  expect(sent.includes(readFileSync(picture).toString("base64"))).toBe(true);
  expect(sent.indexOf("Which varieties?")).toBeLessThan(sent.indexOf("[File: fruit-notes.txt]"));
  expect(sent.indexOf("[File: fruit-notes.txt]")).toBeLessThan(sent.indexOf("How should we ship them?"));
  expect(sent.indexOf("How should we ship them?")).toBeLessThan(sent.indexOf("[Image: packing.png]"));
  const replay = JSON.stringify((await server.watch()).lines);
  expect(replay.includes(name)).toBe(true);
  expect(replay.includes(readFileSync(picture).toString("base64"))).toBe(false);
  expect(replay.includes(JSON.stringify(path).slice(1, -1))).toBe(false);
  const row = prompts(page).last();
  await row.hover();
  await row.getByRole("button", { name: "Rewind to here" }).click();
  await page
    .getByRole("dialog", { name: "Rewind session" })
    .getByRole("button", { name: "Revert and keep changes", exact: true })
    .click();
  await expect(input(page)).toHaveValue(prompt);
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(0);
});

test("CHAT-37: private answers keep images and text in memory and reject binary files", async ({ shared }) => {
  const { page, app } = await openSource(shared, { noSession: true });
  const form = await ask(shared, page);
  const text = "Indigo fruit delivery details.";
  const name = "indigo-fruit.md";
  const photo = "indigo-label.png";
  const canaries = [text, name, photo, Buffer.from(text).toString("base64"), "indigo-binary.dat"];
  await fileInput(form).setInputFiles({ name, buffer: Buffer.from(text), mimeType: "text/plain" });
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await pasteImage(own(form), photo);
  await expect(card(form, photo)).toHaveAttribute("data-state", "done");
  await fileInput(form).setInputFiles({
    name: "indigo-binary.dat",
    buffer: Buffer.from([0, 255, 1]),
    mimeType: "application/octet-stream",
  });
  await expect(card(form, "indigo-binary.dat")).toHaveAttribute("data-state", "error");
  await expect(submitAnswer(form)).toBeDisabled();
  await form.getByRole("button", { name: "Remove indigo-binary.dat" }).click();
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await own(form).fill("From the southern orchard");
  noCanaries(shared.home, canaries);
  await submitAnswer(form).click();
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(shared.model.received(text)).toBe(true);
  noCanaries(shared.home, canaries);
  await app.quit();
  await shared.stopServer();
  noCanaries(shared.home, canaries);
});

test("CHAT-37: a connection loss keeps the file but invalidates its upload until an explicit retry", async ({
  shared,
}) => {
  const { page, server, relay } = await openSource(shared, { relayWindow: true });
  const form = await ask(shared, page);
  const name = "retry-delivery.md";
  const text = "Use the earlier shipment.";
  await own(form).fill(text);
  await fileInput(form).setInputFiles({ name, buffer: Buffer.from("Pear delivery"), mimeType: "text/plain" });
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(1);
  relay!.drop();
  await expect.poll(() => relay!.greetings).toHaveLength(2);
  await expect(chat(page).getByRole("button", { name: "Reconnect", exact: true })).toBeVisible();
  // The question stays with what was written in it. Only the upload is gone.
  await expect(own(form)).toHaveValue(text);
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(0);
  relay!.resume();
  await expect(chat(page).getByRole("button", { name: "Reconnect", exact: true })).toHaveCount(0);
  await expect(card(form, name)).toHaveAttribute("data-state", "error");
  await expect(own(form)).toHaveValue(text);
  await expect(submitAnswer(form)).toBeDisabled();
  expect(shared.model.requests).toHaveLength(2);
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(0);
  await form.getByRole("button", { name: "Upload " + name + " again" }).click();
  await expect(card(form, name)).toHaveAttribute("data-state", "done");
  await submitAnswer(form).click();
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(shared.model.received(name)).toBe(true);
  expect(shared.model.received(text)).toBe(true);
  expect(answerFiles(shared, server.session)).toHaveLength(1);
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
});

test("CHAT-37: the terminal can answer while the window waits for a chunk, discarding the partial upload", async ({
  shared,
}) => {
  const { page, server, relay } = await openSource(shared, { relayWindow: true });
  const form = await ask(shared, page);
  const name = "unsubmitted-pear.txt";
  const text = "Do not submit my answer.";
  await own(form).fill(text);
  await relay!.hold();
  await fileInput(form).setInputFiles({ name, buffer: Buffer.alloc(270_000, 65), mimeType: "text/plain" });
  await relay!.held();
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(1);
  await expect.poll(server.terminal.screen).toContain(fruit.question);
  // Space picks Pears. The third Down passes the typed row and reaches Submit.
  server.terminal.send({ input: { type: "key", char: " ", kind: "press", mods: 0, state: 0 } });
  for (const key of ["Down", "Down", "Down", "Enter"]) server.terminal.key(key);
  await expect(form).toHaveCount(0);
  await relay!.release();
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received(name)).toBe(false);
  expect(shared.model.received(text)).toBe(false);
  expect(JSON.stringify(server.history()).includes(name)).toBe(false);
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(0);
});

test("CHAT-37: dropping an attachment alone is sufficient and a dismissed upload leaves nothing on the host", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const form = await ask(shared, page);
  const name = "dropped-fruit.txt";
  await form.evaluate((node, name) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["the orchard"], name, { type: "text/plain" }));
    node.dispatchEvent(new DragEvent("drop", { dataTransfer: transfer, bubbles: true, cancelable: true }));
  }, name);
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

test("SES-01: model and voice controls move to the active editor while the other draft stays intact", async ({
  shared,
}) => {
  // This case exercises the placement of an available input, even on a host without a microphone.
  // dictation.e2e.ts checks the separate case of the device's actual engine availability.
  shared.env.ADE_FAKE_DICTATION = "Conference pears";
  const { page } = await openSource(shared);
  const form = await ask(shared, page, true);
  const controls = form.locator("[data-question-controls]");
  const model = { name: "Model: fixture/first" };
  const voice = { name: "Start voice input" };
  await expect(controls.getByRole("button", model)).toBeVisible();
  await expect(controls.getByRole("button", voice)).toBeVisible();
  await own(form).fill("Asian pears");
  await form.getByRole("button", { name: "Write a follow-up" }).click();
  await expect(controls).toHaveCount(0);
  await expect(chat(page).getByRole("button", model)).toBeVisible();
  await expect(chat(page).getByRole("button", voice)).toBeVisible();
  await input(page).fill("Do not send this draft yet.");
  await form.getByRole("button", { name: "Return to the answer" }).click();
  await expect(controls.getByRole("button", voice)).toBeVisible();
  await expect(own(form)).toHaveValue("Asian pears");
  await form.getByRole("button", { name: "Next question" }).click();
  await expect(controls.getByRole("button", voice)).toBeVisible();
  await expect(own(form)).toHaveValue("");
  await own(form).fill("Half-size crates");
  await submitAnswer(form).click();
  await expect(form).toHaveCount(0);
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  await expect(input(page)).toHaveValue("Do not send this draft yet.");
  await expect(chat(page).getByRole("button", model)).toBeVisible();
  await expect(chat(page).getByRole("button", voice)).toBeVisible();
  expect(shared.model.received("Do not send this draft yet.")).toBe(false);
  expect(shared.model.received("Half-size crates")).toBe(true);
});

test("CHAT-37: one hundred files span two questions and revisiting the thread preserves only its own drafts", async ({
  shared,
}) => {
  const { page, id, server } = await openSource(shared);
  const form = await ask(shared, page, true);
  const entry = (n: number) => ({
    name: `crate-${n}.txt`,
    mimeType: "text/plain",
    buffer: Buffer.from(`Sample crate ${n}.`),
  });
  const cards = form.locator('[data-slot="attachment"]');
  await own(form).fill("Asian pears");
  await fileInput(form).setInputFiles(Array.from({ length: 99 }, (_, index) => entry(index + 1)));
  await expect(cards).toHaveCount(99);
  await expect(form.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(99, { timeout: 20_000 });
  await form.getByRole("button", { name: "Next question" }).click();
  await expect(cards).toHaveCount(0);
  await own(form).fill("Reusable boxes");
  await fileInput(form).setInputFiles([entry(100), entry(101)]);
  await expect(form.getByRole("alert")).toContainText("up to 100 files across all questions");
  await expect(card(form, "crate-100.txt")).toHaveAttribute("data-state", "done");
  await expect(cards).toHaveCount(1);
  await expect.poll(() => answerFiles(shared, server.session)).toHaveLength(100);
  await page.keyboard.press("ControlOrMeta+n");
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(chat(page).locator('[data-slot="attachment"]')).toHaveCount(0);
  await expect(input(page)).toHaveValue("");
  await page
    .locator('[data-session="' + id + '"]')
    .first()
    .click();
  await expect(own(form)).toHaveValue("Reusable boxes");
  await expect(card(form, "crate-100.txt")).toHaveAttribute("data-state", "done");
  await form.getByRole("button", { name: "Previous" }).click();
  await expect(own(form)).toHaveValue("Asian pears");
  await expect(cards).toHaveCount(99);
  await form.getByRole("button", { name: "Next question" }).click();
  await submitAnswer(form).click();
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  expect(shared.model.received("[File: crate-1.txt]")).toBe(true);
  expect(shared.model.received("[File: crate-100.txt]")).toBe(true);
  expect(shared.model.received("crate-101.txt")).toBe(false);
  expect(answerFiles(shared, server.session)).toHaveLength(100);
});

test("PKEY-05: cursor keys edit the custom answer, multi-select and go back to an unanswered question", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const form = await ask(shared, page, true);
  const pears = form.getByRole("button", { name: "Pears" });
  await pears.focus();
  await page.keyboard.press("ArrowRight");
  await expect(form).toContainText("How should we ship them?");
  await own(form).fill("Sack");
  await own(form).press("ArrowLeft");
  await expect(form).toContainText("How should we ship them?");
  await own(form).press("Enter");
  await expect(form.getByText("Not answered")).toBeVisible();
  await page.keyboard.press("ArrowLeft");
  await expect(form).toContainText("How should we ship them?");
  await page.keyboard.press("ArrowLeft");
  await expect(form).toContainText("Which varieties?");
  await expect(pears).toBeFocused();
  await page.keyboard.press("ArrowDown");
  const apples = form.getByRole("button", { name: "Apples" });
  await expect(apples).toBeFocused();
  await page.keyboard.press("Space");
  await expect(apples).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("ArrowUp");
  await expect(pears).toBeFocused();
  if (process.platform === "darwin") {
    await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 2;
      Object.defineProperty(navigator.clipboard, "read", {
        value: async () => [
          new ClipboardItem({
            "image/png": new Promise<Blob>((resolve, reject) =>
              canvas.toBlob((image) => (image ? resolve(image) : reject())),
            ),
          }),
        ],
      });
    });
    await page.keyboard.press("Control+v");
    await expect(card(form, "clipboard.png")).toHaveAttribute("data-state", "done");
  }
  await page.keyboard.press("Enter");
  await expect(pears).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Enter");
  await expect(pears).toHaveAttribute("aria-pressed", "false");
  await page.keyboard.press("ArrowRight");
  await expect(form).toContainText("How should we ship them?");
  await own(form).press("Enter");
  await expect(form.getByText("Not answered")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  const answer = JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1));
  expect(answer).toContain("Apples");
  expect(answer).not.toContain("Pears, Apples");
  expect(answer).toContain("Sack");
});

test("PKEY-27 PKEY-35: digits, Tab and typing answer several questions, and a review sends or cancels them", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const form = await ask(shared, page, true);
  const option = (name: string) => form.getByRole("button", { name });
  const key = (value: string) => page.keyboard.press(value);
  await option("Pears").focus();
  await key("2");
  await expect(option("Apples")).toHaveAttribute("aria-pressed", "true");
  if (process.platform === "darwin") {
    await key("Control+n");
    await expect(option("Apples")).toBeFocused();
    await key("Control+p");
    await expect(option("Pears")).toBeFocused();
  }
  // The digit after the last option is the answer of the user's own.
  await key("3");
  await expect(own(form)).toBeFocused();
  await expect(own(form)).toHaveValue("");
  await page.keyboard.type("Quince");
  await expect(async () => {
    await key("ArrowUp");
    await expect(option("Apples")).toBeFocused({ timeout: 300 });
  }).toPass();
  await key("Tab");
  await expect(form).toContainText("How should we ship them?");
  await expect(option("Boxes")).toBeFocused();
  await key("Shift+Tab");
  await expect(form).toContainText("Which varieties?");
  await expect(own(form)).toHaveValue("Quince");
  await key("Tab");
  // A letter on an option starts the answer with that letter.
  await expect(option("Boxes")).toBeFocused();
  await page.keyboard.type("crate");
  await expect(own(form)).toBeFocused();
  for (const [breaks, line] of [
    ["Shift+Enter", "lined"],
    ["Alt+Enter", "with"],
    // Off macOS Ctrl+J opens the terminal panel, as everywhere in the window.
    [process.platform === "darwin" ? "Control+j" : "Shift+Enter", "straw"],
  ]) {
    await key(breaks!);
    await page.keyboard.type(line!);
  }
  await expect(own(form)).toHaveValue("crate\nlined\nwith\nstraw");
  await key("Enter");
  const review = form.getByRole("region", { name: "Question and its options" });
  await expect(review).toContainText("Review your answers");
  await expect(review.locator("dd")).toHaveText(["Apples, Quince", "crate\nlined\nwith\nstraw"]);
  await capture(page, "question-review");
  await expect(option("Submit answers")).toBeFocused();
  await key("ArrowDown");
  await expect(option("Cancel")).toBeFocused();
  await key("ArrowUp");
  await expect(option("Submit answers")).toBeFocused();
  for (const back of ["Shift+Tab", "ArrowLeft"]) {
    await key(back);
    await expect(form).toContainText("How should we ship them?");
    await expect(option("Boxes")).toBeFocused();
    await key("ArrowRight");
    await expect(option("Submit answers")).toBeFocused();
  }
  expect(server.observer.lines.filter((line) => line.resolved)).toHaveLength(0);
  await key("1");
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  const answer = JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1));
  for (const text of ["Apples", "Quince", "straw"]) expect(answer).toContain(text);

  // Enter on Cancel, 2 and Esc reject the questions, and the turn ends with nothing asked of the model.
  for (const [count, reject] of [["ArrowDown", "Enter"], ["2"], ["ArrowLeft", "Escape"]].entries()) {
    const asked = shared.model.requests.length;
    const again = await ask(shared, page, true);
    await again.getByRole("button", { name: "Pears" }).focus();
    for (const step of ["ArrowRight", "ArrowRight", ...reject]) await key(step);
    await expect(again).toHaveCount(0);
    await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end").length).toBe(count + 3);
    expect(shared.model.requests).toHaveLength(asked + 1);
    // The answer the model never came to ask for.
    shared.model.replies.length = 0;
  }
});

test("PKEY-36: a question taller than its box scrolls, and an option out of sight is shown before it is picked", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const question = Array.from({ length: 80 }, (_, n) => "Crate " + n + ".").join("\n\n");
  shared.model.replies.push(
    { tool: { id: "tall", name: "AskUserQuestion", input: { questions: [{ ...packaging, question }] } } },
    { text: "Answer confirmed." },
  );
  await submit(page, prompt);
  const form = chat(page).getByRole("region", { name: "Question from the agent" });
  const box = form.getByRole("region", { name: "Question and its options" });
  const boxes = form.getByRole("button", { name: "Boxes" });
  await expect(form).toBeVisible();
  await expect(boxes).not.toBeInViewport();
  await expect(submitAnswer(form)).toBeInViewport();
  await boxes.focus();
  await expect(boxes).toBeInViewport();
  const top = () =>
    box.evaluate((node) => [node, ...node.querySelectorAll("*")].find((e) => e.scrollTop > 0) !== undefined);
  await expect(async () => {
    await page.keyboard.press("PageUp");
    await expect(boxes).not.toBeInViewport({ timeout: 200 });
  }).toPass();
  for (const press of ["Enter", "Space"]) {
    await page.keyboard.press(press);
    await expect(boxes).toBeInViewport();
    await expect(boxes).toHaveAttribute("aria-pressed", "false");
    await expect(async () => {
      await page.keyboard.press("PageUp");
      expect(await top()).toBe(false);
    }).toPass();
  }
  await page.keyboard.press("PageDown");
  await expect.poll(top).toBe(true);
  await page.keyboard.press("PageUp");
  await box.hover();
  await page.mouse.wheel(0, 20_000);
  await expect(boxes).toBeInViewport();
  await expect(submitAnswer(form)).toBeInViewport();
  await page.keyboard.press("Enter");
  await expect(replies(page).last()).toContainText("Answer confirmed.");
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1))).toContain("Boxes");
});
