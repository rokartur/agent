import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chat, openSource, replies, submit } from "./serve-command-fixture";
import { test, expect, transcriptOf } from "./serve-fixture";

for (const trusted of [true, false])
  test("EVT-04 edit hook with trust=" + trusted, async ({ shared }) => {
    test.skip(process.platform === "win32", "The test hook is a POSIX shell command.");
    // A file that appears after startup must still be gated by project trust.
    const { page } = await openSource(shared, { trustProject: trusted });
    const config = join(shared.cwd, ".agents", "edit-hooks.json");
    mkdirSync(join(shared.cwd, ".agents"), { recursive: true });
    const marker = join(shared.cwd, "hook.log");
    const check = "echo verified >> hook.log";
    const fail = "echo 'Fruit mismatch 492' >&2; exit 1";
    writeFileSync(config, JSON.stringify({ onStop: { "*.md": [check, fail] } }));
    shared.model.replies.push(
      { tool: { name: "Write", id: "edit", input: { file_path: join(shared.cwd, "plan.md"), content: "Pear" } } },
      { text: "Edited." },
    );
    await submit(page, "Write a plan.");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await allow.click();
    const notes = chat(page).locator('[data-row="note"]');
    if (!trusted) {
      await expect(notes.last()).toContainText("project is not trusted");
      expect(existsSync(marker)).toBe(false);
      expect(shared.model.requests).toHaveLength(3);
      return;
    }
    await expect(allow).toBeVisible();
    expect(existsSync(marker)).toBe(false);
    await allow.click();
    await expect(notes.filter({ hasText: check })).toContainText("* edit-hooks: " + check);
    expect(readFileSync(marker, "utf8").trim()).toBe("verified");
    const release = shared.model.pause({ text: "Review finished." });
    try {
      await allow.click();
      const failure = notes.filter({ hasText: "failed:" });
      await expect(failure).toContainText("Fruit mismatch 492");
      await expect(failure.locator("p")).toHaveClass(/text-danger/);
      await expect
        .poll(() => JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1)))
        .toContain("Fruit mismatch 492");
      writeFileSync(config, JSON.stringify({ onStop: {} }));
    } finally {
      release();
    }
    await expect(replies(page).last()).toContainText("Review finished.");
  });

test("EVT-08 PushNotification emits the terminal sequence only in the background", async ({ shared }) => {
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), notifications: true }));
  const { page, id, server } = await openSource(shared);
  const terminal = server.handshake({
    size: [120, 40],
    env: { TERM_PROGRAM: "tuni" },
    environment: "local",
    environments: ["local"],
  });
  await expect.poll(terminal.screen).not.toBe("");
  for (const focused of [true, false]) {
    const message = focused ? "Foreground 158" : "Background 389";
    terminal.send({ input: { type: "focus", focused } });
    shared.model.replies.push(
      { tool: { id: "push-" + focused, name: "PushNotification", input: { message } } },
      { text: "Done " + focused },
    );
    await submit(page, "Notify " + focused);
    await expect(replies(page).last()).toContainText("Done " + focused);
  }
  await expect
    .poll(() => terminal.notifications.filter((text) => text.endsWith("389") || text.endsWith("158")))
    .toEqual(["Background 389"]);
  expect((await transcriptOf(page, id)).records.some((record) => record.event.type === "push")).toBe(false);
});

test("EVT-10 live turn timings, uncached counts, max tokens, refusal and cancellation", async ({ shared }) => {
  const { page, id, server } = await openSource(shared);
  shared.model.replies.push({ text: "Done.", inputTokens: 123, cacheRead: 40, cacheWrite: 20 });
  const footer = chat(page).locator('[data-row="footer"]').last();
  await submit(page, "Count this turn.");
  await expect(footer).toContainText("123 in, 10 out");
  await expect(footer).toContainText("Session ");
  await expect(footer.getByRole("button")).toHaveCount(0);
  const records = (await transcriptOf(page, id)).records.map((record) => record.event);
  const timing = records.findLast((event) => event.type === "turn_timing");
  expect(timing?.elapsed_ms).toBeGreaterThan(0);
  expect(timing?.session_ms).toBeGreaterThan(timing!.elapsed_ms);
  expect(records.findLast((event) => event.type === "turn_end")?.tokens).toMatchObject({
    input: 123,
    cached: 40,
    output: 10,
    total: 193,
  });
  shared.model.replies.push({ text: "Cut.", maxTokens: true });
  await submit(page, "Stop at limit.");
  await expect(footer).toContainText("Ended (max tokens)");
  await expect(chat(page)).toContainText("Stopped: max_tokens");
  shared.model.replies.push({ text: "Declined.", refusal: true });
  await submit(page, "Refuse.");
  await expect(footer).toContainText("Ended (refusal)");
  const release = shared.model.pause({ text: "Paused input." });
  try {
    await submit(page, "Wait.");
    await expect(replies(page).last()).toContainText("Paused input.");
    server.observer.send({ cancel: true });
    await expect(footer).toContainText("You stopped after");
  } finally {
    release();
  }
});
