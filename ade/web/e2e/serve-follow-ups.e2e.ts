import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { png } from "./media-fixtures";
import { chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("KEY-01: queued on the server keeps later input behind it even when Alt+Enter asks for steering", async ({
  shared,
}) => {
  const file = join(shared.home, ".agents", "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), mid_turn: "queued" }));
  const { page, server } = await openSource(shared);
  const release = shared.model.pause({ text: "Review pending." });
  shared.model.replies.push({ text: "First note." }, { text: "Second note." });
  try {
    await submit(page, "Review the orchard.");
    await expect(replies(page).last()).toContainText("Review pending.");
    await submit(page, "Inspect pears.");
    await expect.poll(server.terminal.screen).toContain("Inspect pears.");
    await expect.poll(server.terminal.screen).toContain("Queued");
    await input(page).fill("Inspect plums.");
    await input(page).press("Alt+Enter");
    await expect.poll(server.terminal.screen).toContain("Inspect plums.");
    expect(shared.model.requests).toHaveLength(2);
  } finally {
    release();
  }
  await expect(replies(page).last()).toContainText("Second note.");
  expect(shared.model.requests).toHaveLength(4);
  expect(JSON.stringify(shared.model.requests[2]!.messages.at(-1))).toContain("Inspect pears.");
  expect(JSON.stringify(shared.model.requests[3]!.messages.at(-1))).toContain("Inspect plums.");
  expect(server.observer.lines.filter((line) => line.steered)).toHaveLength(0);
});

test("KEY-01: a message sent during a local command waits in the window and opens no new thread", async ({
  shared,
}) => {
  const { page, id, server } = await openSource(shared);
  shared.model.replies.push({ text: "Pears inspected." });
  server.terminal.prompt("!until [ -e finished ]; do sleep 0.1; done");
  await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await input(page).fill("Inspect pears.");
  await input(page).press("ControlOrMeta+Alt+Enter");
  await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("Inspect pears.");
  writeFileSync(join(shared.cwd, "finished"), "");
  await expect(replies(page).last()).toContainText("Pears inspected.");
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  expect(shared.model.requests).toHaveLength(2);
});

test("KEY-01: a waiting slash command keeps later prompts behind it, shell escapes stay out of the model", async ({
  shared,
}) => {
  const { page } = await openSource(shared, { trustProject: true });
  const release = shared.model.pause({ text: "Checking receipts." });
  const list = chat(page).getByRole("list", { name: "Queued messages" });
  try {
    await submit(page, "Check the orchard.");
    await expect(replies(page).last()).toContainText("Checking receipts.");
    await submit(page, "/context ");
    await expect(list).toContainText("/context");
    await submit(page, "!echo orchard-private");
    await expect(list).toContainText("!echo orchard-private");
    await submit(page, "Wait behind the command.");
    await expect(list.getByRole("listitem")).toHaveCount(3);
    await expect(dialog(page, "/context")).toBeHidden();
    expect(shared.model.requests).toHaveLength(2);
  } finally {
    release();
  }
  await expect(dialog(page, "/context")).toBeVisible();
  await page.keyboard.press("Escape");
  const review = dialog(page, "Run local command?");
  await expect(review).toContainText("echo orchard-private");
  await review.getByRole("button", { name: "Cancel" }).click();
  await expect(list).toContainText("Command cancelled");
  await expect(list.getByRole("listitem")).toHaveCount(2);
  expect(shared.model.received("orchard-private")).toBe(false);
  expect(shared.model.received("Wait behind the command.")).toBe(false);
});

test("KEY-07: Option+Up restores this window's steering, queue and numbered images after the existing draft", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const release = shared.model.pause({ text: "Sorting receipts." });
  const field = input(page);
  const list = chat(page).getByRole("list", { name: "Queued messages" });
  const done = chat(page).locator('[data-slot="attachment"][data-state="done"]');
  const add = async (name: string) => {
    await chat(page)
      .locator('input[type="file"]')
      .setInputFiles({ name, mimeType: "image/png", buffer: png(10, 10, [90, 160, 60]) });
    await expect(done).toHaveCount(1);
  };
  try {
    await submit(page, "Sort the receipts.");
    await expect(replies(page).last()).toContainText("Sorting receipts.");
    await submit(page, "Use initials.");
    await expect.poll(server.terminal.screen).toContain("Steering");
    await field.fill("List receipts.");
    await field.press("Alt+Enter");
    await expect.poll(server.terminal.screen).toContain("List receipts.");
    await add("second.png");
    await submit(page, "Check [Image #1].");
    await expect(list).toContainText("Check [Image #1].");
    await expect(done).toHaveCount(0);
    await add("first.png");
    await field.fill("Original [Image #1].");
    await field.press("Alt+ArrowUp");
    const restored = "Original [Image #1].\n\nUse initials.\n\nList receipts.\n\nCheck [Image #2].";
    await expect(field).toHaveValue(restored);
    await expect(done).toHaveCount(2);
    await expect(list).toHaveCount(0);
    // The first terminal keeps a rolling log of painted text. A new one gets just the live frame.
    const rejoined = await shared.attach();
    await expect.poll(rejoined.terminal.screen).toContain("Sorting receipts.");
    expect(rejoined.terminal.screen()).not.toContain("List receipts.");
    expect(rejoined.terminal.screen()).not.toContain("Use initials.");
    await field.press("Alt+ArrowUp");
    await expect(field).toHaveValue(restored);
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  expect(shared.model.requests).toHaveLength(2);
  expect(shared.model.received("Use initials.")).toBe(false);
  expect(shared.model.received("List receipts.")).toBe(false);
});

test("KEY-01: an explicit device Steer preference overrides queued, but Enter respects waiting messages", async ({
  shared,
}) => {
  const file = join(shared.home, ".agents", "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), mid_turn: "queued" }));
  const { page, server } = await openSource(shared);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Chat", exact: true })
    .click();
  await settings.getByRole("combobox", { name: "Follow-up behavior" }).click();
  await page.getByRole("option", { name: "Steer", exact: true }).click();
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  const release = shared.model.pause({ text: "Review pending." });
  try {
    await submit(page, "Review apples.");
    await expect(replies(page).last()).toContainText("Review pending.");
    await submit(page, "Use initials.");
    await expect.poll(server.terminal.screen).toContain("Steering");
    const field = input(page);
    await field.fill("Check orchard.");
    await field.press("Alt+Enter");
    await expect.poll(server.terminal.screen).toContain("Queued");
    await submit(page, "Then report.");
    await expect.poll(server.terminal.screen).toContain("Then report.");
    await expect(field).toHaveValue("");
    await field.press("Alt+ArrowUp");
    await expect(field).toHaveValue("Use initials.\n\nCheck orchard.\n\nThen report.");
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  expect(shared.model.requests).toHaveLength(2);
});

test("DYN-02 and KEY-01: queued local shell commands require individual review, share only ! and show both results", async ({
  shared,
}) => {
  const windows = process.platform === "win32";
  if (windows) {
    const settings = join(shared.home, ".agents", "settings.json");
    writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), shell: "cmd" }));
  }
  const print = windows ? "type" : "cat";
  const picked = join(shared.cwd, "picked.txt");
  writeFileSync(picked, "");
  writeFileSync(join(shared.cwd, "included.txt"), "shared-receipt-812\n");
  writeFileSync(join(shared.cwd, "excluded.txt"), "private-receipt-942\n");
  const { page } = await openSource(shared, { trustProject: true });
  const review = dialog(page, "Run local command?");
  const run = review.getByRole("button", { name: "Run command", exact: true });
  const list = chat(page).getByRole("list", { name: "Queued messages" });
  const printed = () => readFileSync(picked, "utf8").replaceAll("\r", "");
  await submit(page, "!");
  await expect(input(page)).toHaveValue("");
  await expect(review).toBeHidden();
  const release = shared.model.pause({ text: "Review pending." });
  shared.model.replies.push({ text: "Review finished." });
  try {
    await submit(page, "Review apples.");
    await expect(replies(page).last()).toContainText("Review pending.");
    // cmd would put the space before && in the file, so the parentheses end the echo.
    await submit(page, "!(echo apples)>> picked.txt && " + print + " included.txt");
    await submit(page, "!!(echo pears)>> picked.txt && " + print + " excluded.txt");
    await submit(page, "Compare the receipts.");
    await expect(list.getByRole("listitem")).toHaveCount(3);
    await expect(review).toBeHidden();
    expect(shared.model.requests).toHaveLength(2);
  } finally {
    release();
  }
  await expect(review).toContainText("included.txt");
  await expect(review).toContainText("will be included");
  await expect(review).toContainText("Working directory");
  await expect(review).toBeVisible();
  expect(printed()).toBe("");
  await run.click();
  await expect(review).toContainText("excluded.txt");
  await expect(review).toContainText("stay out");
  expect(printed()).toBe("apples\n");
  expect(shared.model.requests).toHaveLength(2);
  await run.click();
  await expect(replies(page).last()).toContainText("Review finished.");
  expect(printed()).toBe("apples\npears\n");
  const messages = JSON.stringify(shared.model.requests.at(-1)!.messages);
  expect(messages).toContain("Compare the receipts.");
  expect(messages).toContain("shared-receipt-812");
  expect(messages).not.toContain("private-receipt-942");
  expect(messages).not.toContain("excluded.txt");
  await chat(page).locator('[data-row="tools"]').last().scrollIntoViewIfNeeded();
  await expect(chat(page).locator('[data-shell-result="completed"]')).toHaveText([
    /shared-receipt-812/,
    /private-receipt-942/,
  ]);
});

test("DYN-02: untrusted local projects refuse shell escapes without falling through to a model", async ({ shared }) => {
  const { page } = await openSource(shared);
  const picked = join(shared.cwd, "picked.txt");
  writeFileSync(picked, "");
  await submit(page, "!echo apples>> picked.txt");
  await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText("Review project trust");
  await expect(dialog(page, "Run local command?")).toBeHidden();
  expect(readFileSync(picked, "utf8")).toBe("");
  expect(shared.model.requests).toHaveLength(1);
});

test("DYN-02: a direct send click shows a review and a failed command shows its output", async ({ shared }) => {
  const { page } = await openSource(shared, { trustProject: true });
  const review = dialog(page, "Run local command?");
  await input(page).fill("!!echo orchard-failure && exit 1");
  await chat(page).getByRole("button", { name: "Run command", exact: true }).click();
  await expect(review).toContainText("orchard-failure");
  await review.getByRole("button", { name: "Run command", exact: true }).click();
  await expect(chat(page).locator('[data-shell-result="failed"]')).toContainText("Command failed");
  await expect(chat(page).locator('[data-shell-result="failed"]')).toContainText("orchard-failure");
  expect(shared.model.requests).toHaveLength(1);
});

test("DYN-02: ordinary controls and untrusted form submissions cannot request a command", async ({ shared }) => {
  const { page, server } = await openSource(shared, { trustProject: true });
  const ordinary = await server.managed();
  try {
    ordinary.send({ control: { id: 987, method: "shell_preview", text: "!echo pears" } });
    await expect
      .poll(() => ordinary.lines.find((line) => line.control?.id === 987)?.control?.error)
      .toContain("unavailable");
  } finally {
    await ordinary.disconnect();
  }
  // The app has no form for a script to submit; what is not exactly the typed command is refused in the same way.
  await chat(page)
    .locator('input[type="file"]')
    .setInputFiles({ name: "pears.md", mimeType: "text/markdown", buffer: Buffer.from("pears") });
  await expect(chat(page).locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
  await submit(page, "!echo pears");
  await expect(chat(page).getByRole("alert")).toContainText("Submit the command directly");
  await expect(dialog(page, "Run local command?")).toBeHidden();
  await expect(input(page)).toHaveValue("!echo pears");
  expect(shared.model.requests).toHaveLength(1);
});

test("DYN-02: a project denial installed between preview and approval prevents execution", async ({ shared }) => {
  const { page } = await openSource(shared, { trustProject: true });
  const picked = join(shared.cwd, "picked.txt");
  writeFileSync(picked, "");
  await submit(page, "!echo apples>> picked.txt");
  const review = dialog(page, "Run local command?");
  await expect(review).toBeVisible();
  const file = join(shared.home, ".agents", "settings.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), permissions: { deny: ["Bash"] } }));
  await review.getByRole("button", { name: "Run command", exact: true }).click();
  await expect(chat(page).getByRole("list", { name: "Queued messages" })).toContainText(
    "unavailable under the current session permissions",
  );
  expect(readFileSync(picked, "utf8")).toBe("");
  expect(shared.model.requests).toHaveLength(1);
});

test("DYN-02: even an explicit local-shell offer is refused over a managed connection", async ({ shared }) => {
  shared.startCLI({ trustProject: true });
  const server = await shared.attach();
  const client = server.handshake({
    capabilities: ["events", "session_controls", "mode_limit", "plugin_status", "local_shell"],
    max_mode: "full-access",
  });
  try {
    await expect.poll(() => client.lines.some((line) => line.live)).toBe(true);
    expect(client.lines[0]?.capabilities).not.toContain("local_shell");
    client.send({ control: { id: 123, method: "shell_preview", text: "!echo pears" } });
    await expect
      .poll(() => client.lines.find((line) => line.control?.id === 123)?.control?.error)
      .toContain("unavailable");
    expect(shared.model.requests).toHaveLength(0);
  } finally {
    await client.disconnect();
  }
});

test("DYN-02: command tickets stay on the original connection and expire on reconnect", async ({ shared }) => {
  shared.startCLI({ trustProject: true });
  const server = await shared.attach();
  const caps = ["events", "session_controls", "local_shell", "plugin_status"];
  const first = await server.watch(undefined, caps);
  const review = { id: 411, method: "shell_preview", text: "!!echo pears" };
  first.send({ control: review });
  const result = () => first.lines.find((line) => line.control?.id === 411)?.control;
  await expect.poll(result).toBeDefined();
  const reply = result();
  expect(reply?.error).toBeUndefined();
  const ticket = (reply?.result as { ticket?: number })?.ticket;
  expect(ticket).toEqual(expect.any(Number));
  expect(reply?.result).toMatchObject({ command: "echo pears", keep: false });
  await first.disconnect();
  const second = await server.watch(undefined, caps);
  try {
    second.send({ control: { id: 412, method: "shell_run", ticket } });
    await expect.poll(() => second.lines.find((line) => line.control?.id === 412)?.control?.error).toContain("expired");
    expect(server.observer.lines.some((line) => line.turn === "start")).toBe(false);
    expect(shared.model.requests).toHaveLength(0);
  } finally {
    await second.disconnect();
  }
});

for (const chord of [["Control+Enter"], ["Control+x", "Control+s"]])
  test(`KEY-43: ${chord.join(" ")} sends the draft and everything waiting into the running turn at once`, async ({
    shared,
  }) => {
    test.skip(
      chord.length === 1 && process.platform !== "darwin",
      "Off macOS Ctrl+Enter is the window's other follow-up, and the chord sends now.",
    );
    const { page, server } = await openSource(shared);
    const field = input(page);
    const release = shared.model.pause({ text: "Sorting receipts." });
    shared.model.replies.push({ text: "Read all three." });
    try {
      await submit(page, "Sort the receipts.");
      await expect(replies(page).last()).toContainText("Sorting receipts.");
      await field.fill("List pears.");
      await field.press("Alt+Enter");
      await expect.poll(server.terminal.screen).toContain("List pears.");
      await field.fill("List plums.");
      await field.press("Alt+Enter");
      await expect.poll(server.terminal.screen).toContain("List plums.");
      await field.fill("Use initials.");
      for (const stroke of chord) await field.press(stroke);
      await expect(field).toHaveValue("");
      // The model still holds its answer: nothing but the key ended the wait.
      await expect(replies(page).last()).toContainText("Read all three.");
    } finally {
      release();
    }
    expect(shared.model.requests).toHaveLength(3);
    const sent = JSON.stringify(shared.model.requests[2]!.messages);
    for (const text of ["List pears.", "List plums.", "Use initials."]) expect(sent).toContain(text);
    await expect(chat(page).locator("[data-prompt-stash-badge]")).toHaveCount(0);
  });

test("KEY-31: Ctrl+B moves the running command to the background and says when nothing runs", async ({ shared }) => {
  test.skip(process.platform === "win32", "The command is a POSIX one.");
  const { page } = await openSource(shared);
  const field = input(page);
  const notice = chat(page).locator("[data-composer-notice]");
  const command = "while [ ! -f go ]; do sleep 0.1; done; echo pears counted";
  const release = shared.model.pause({
    text: "Counting pears.",
    tool: { id: "count", name: "Bash", input: { command, description: "Count pears" } },
  });
  shared.model.replies.push({ text: "It counts on behind us." }, { text: "The count is in." });
  await submit(page, "Count the pears.");
  await expect(replies(page).last()).toContainText("Counting pears.");
  await field.fill("Keep this draft");
  await field.press("Control+b");
  await expect(notice).toContainText("No command or subagent runs in the foreground");
  release();
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(async () => {
    await field.press("Control+b");
    await expect(notice).toContainText("Moving running job to background", { timeout: 500 });
  }).toPass();
  await expect(replies(page).last()).toContainText("It counts on behind us.");
  await expect(field).toHaveValue("Keep this draft");
  writeFileSync(join(shared.cwd, "go"), "");
  await expect(replies(page).last()).toContainText("The count is in.");
  expect(JSON.stringify(shared.model.requests.at(-1)!.messages)).toContain("pears counted");
});

test("KEY-43: Control+x Control+s sends the messages of the window's own queue too, in order", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const field = input(page);
  const list = chat(page).getByRole("list", { name: "Queued messages" });
  const release = shared.model.pause({ text: "Sorting receipts." });
  shared.model.replies.push({ text: "Read all three." });
  try {
    await submit(page, "Sort the receipts.");
    await expect(replies(page).last()).toContainText("Sorting receipts.");
    // A waiting command keeps later messages in the window, where they stay when it is removed.
    await submit(page, "/context ");
    await submit(page, "List pears.");
    await submit(page, "List plums.");
    await expect(list.getByRole("listitem")).toHaveCount(3);
    await list.getByRole("listitem").first().getByRole("button", { name: "Remove", exact: false }).click();
    await expect(list.getByRole("listitem")).toHaveCount(2);
    expect(server.terminal.screen()).not.toContain("List pears.");
    await field.fill("Use initials.");
    for (const stroke of ["Control+x", "Control+s"]) await field.press(stroke);
    await expect(field).toHaveValue("");
    await expect(list).toHaveCount(0);
    await expect(replies(page).last()).toContainText("Read all three.");
  } finally {
    release();
  }
  expect(shared.model.requests).toHaveLength(3);
  const sent = JSON.stringify(shared.model.requests[2]!.messages);
  const places = ["List pears.", "List plums.", "Use initials."].map((text) => sent.indexOf(text));
  expect(places.every((place) => place > 0)).toBe(true);
  expect(places).toEqual([...places].sort((a, b) => a - b));
});

test("KEY-43: with a command waiting, Control+x Control+s ends the turn and the queue goes on in order", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const field = input(page);
  const list = chat(page).getByRole("list", { name: "Queued messages" });
  const release = shared.model.pause({ text: "Sorting receipts." });
  shared.model.replies.push({ text: "Pears listed." });
  try {
    await submit(page, "Sort the receipts.");
    await expect(replies(page).last()).toContainText("Sorting receipts.");
    await submit(page, "/context ");
    await expect(list.getByRole("listitem")).toHaveCount(1);
    await field.fill("List pears.");
    for (const stroke of ["Control+x", "Control+s"]) await field.press(stroke);
    // The model still holds its answer: only the key ended the turn.
    await expect(dialog(page, "/context")).toBeVisible();
    await expect(field).toHaveValue("");
    await page.keyboard.press("Escape");
    await expect(replies(page).last()).toContainText("Pears listed.");
    await expect(list).toHaveCount(0);
  } finally {
    release();
  }
  expect(shared.model.requests).toHaveLength(3);
  expect(JSON.stringify(shared.model.requests[2]!.messages.at(-1))).toContain("List pears.");
});

test("KEY-31: Ctrl+B moves a running subagent to the background, and its answer still arrives", async ({ shared }) => {
  const { page } = await openSource(shared);
  const field = input(page);
  const notice = chat(page).locator("[data-composer-notice]");
  const task = "Count the Conference pears.";
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  shared.model.scriptChild(task, { text: "Conference: 41 pears.", wait });
  shared.model.replies.push(
    {
      text: "Asking a scout.",
      tool: { id: "scout", name: "Agent", input: { prompt: task, description: "Pear count" } },
    },
    { text: "The scout counts on behind us." },
    { text: "The scout is back." },
  );
  try {
    await submit(page, "Have the pears counted.");
    await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
    await field.fill("Keep this draft");
    // The subagent has its task, so the turn waits for it.
    await expect.poll(() => shared.model.received(task)).toBe(true);
    await expect(async () => {
      await field.press("Control+b");
      await expect(notice).toContainText("Moving running job to background", { timeout: 500 });
    }).toPass();
    await expect(replies(page).last()).toContainText("The scout counts on behind us.");
    expect(JSON.stringify(shared.model.requests.at(-1)!.messages)).toContain(
      "Moved sa-1 (Pear count) to the background",
    );
    await expect(field).toHaveValue("Keep this draft");
  } finally {
    release();
  }
  await expect(replies(page).last()).toContainText("The scout is back.", { timeout: 15000 });
  expect(JSON.stringify(shared.model.requests.at(-1)!.messages)).toContain("Conference: 41 pears.");
});
