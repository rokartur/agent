import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { type Page } from "@playwright/test";
import { dialog, input, openSource, replies, submit, chat } from "./serve-command-fixture";
import { expect, findExisting, test } from "./serve-fixture";
import { invoke } from "./app";

function readSettings(home: string) {
  return JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"));
}

async function open(page: Page, command: string) {
  await submit(page, command + " ");
  const panel = dialog(page, command.split(" ")[0]!);
  await expect(panel).toBeVisible();
  return panel;
}

test("CMD-11 and CMD-12: search configuration, change theme and keep unrelated preferences", async ({ shared }) => {
  const settings = join(shared.home, ".agents", "settings.json");
  const original = readSettings(shared.home);
  writeFileSync(settings, JSON.stringify({ ...original, custom_metadata: { marker: "orchard-119" } }));
  const { page, server } = await openSource(shared);
  server.terminal.prompt("/settings ");
  for (const tab of ["Status", "Config", "Usage", "Stats", "Skill Profiles"])
    await expect.poll(server.terminal.screen).toContain(tab);
  server.terminal.key("Esc");
  const all = await open(page, "/settings");
  await expect(all).toContainText("Theme · auto");
  await all.getByPlaceholder("Filter choices").fill("Theme");
  await expect(all).toContainText("Syntax theme");
  await expect(all).not.toContainText("Auto-compact");
  await page.keyboard.press("Escape");
  await expect(all.getByPlaceholder("Filter choices")).toHaveValue("");
  await page.keyboard.press("Escape");
  const filtered = await open(page, "/config Theme");
  await expect(filtered).toContainText("Syntax theme · auto");
  await expect(filtered).not.toContainText("Permission mode");
  await page.keyboard.press("Escape");
  const theme = await open(page, "/theme");
  await theme.getByRole("button", { name: "dark-daltonized", exact: true }).click();
  await expect.poll(() => readSettings(shared.home).theme).toBe("dark-daltonized");
  await expect(page.getByRole("dialog")).toContainText("Theme · dark-daltonized");
  await page.keyboard.press("Escape");
  expect(readSettings(shared.home).custom_metadata).toEqual({ marker: "orchard-119" });
  expect(readSettings(shared.home).custom_providers).toMatchObject(original.custom_providers);
  expect(shared.model.requests).toHaveLength(1);
});

test("CMD-17: fast cycles once per command and leaves unsupported provider requests standard", async ({ shared }) => {
  const { page } = await openSource(shared);
  await expect(chat(page).getByRole("button", { name: /^Speed/ })).toHaveCount(0);
  for (const speed of ["fast", "ultrafast", "standard"]) {
    const panel = await open(page, "/fast");
    await expect(panel).toContainText("Speed: " + speed);
    expect(readSettings(shared.home).speed ?? "standard").toBe(speed);
    await page.keyboard.press("Escape");
    shared.model.replies.push({ text: "Applied " + speed });
    await submit(page, "Check " + speed);
    await expect(replies(page).last()).toContainText("Applied " + speed);
    expect(shared.model.requests.at(-1)).not.toHaveProperty("service_tier");
    expect(shared.model.requests.at(-1)).not.toHaveProperty("speed");
  }
  // CMD-87: a named value sets the speed whatever it was, and this provider still gets no speed field.
  for (const [value, speed] of [
    ["on", "fast"],
    ["on", "fast"],
    ["off", "standard"],
    ["off", "standard"],
    ["on", "fast"],
  ]) {
    const panel = await open(page, "/fast " + value);
    await expect(panel).toContainText("Speed: " + speed);
    expect(readSettings(shared.home).speed ?? "standard").toBe(speed);
    await page.keyboard.press("Escape");
  }
  await submit(page, "/fast maybe ");
  await expect(chat(page).getByRole("alert")).toContainText("Usage: /fast [on|off|standard|fast|ultrafast]");
  expect(readSettings(shared.home).speed).toBe("fast");
  shared.model.replies.push({ text: "Applied on" });
  await submit(page, "Check on");
  await expect(replies(page).last()).toContainText("Applied on");
  expect(shared.model.requests.at(-1)).not.toHaveProperty("service_tier");
  expect(shared.model.requests.at(-1)).not.toHaveProperty("speed");
  expect(shared.model.requests).toHaveLength(5);
});

test("CMD-39, CMD-51 and CMD-52: usage totals follow the running session and empty accounts offer login", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const usage = await open(page, "/usage");
  for (const scope of ["Session", "24 hours", "7 days", "All"]) {
    await expect(usage).toContainText(scope + " · 110 tokens · cost unavailable");
  }
  await expect(usage).toContainText("fixture/first · ↑100 ↓10 cache 0");
  await usage.getByRole("button", { name: "Show accounts" }).click();
  await expect(page.getByRole("dialog")).toContainText("No accounts. Add one with /login.");
  await page.keyboard.press("Escape");
  const account = await open(page, "/account");
  await expect(account).toContainText("No accounts. Add one with /login.");
  await page.keyboard.press("Escape");
  server.terminal.prompt("/logout ");
  await expect.poll(server.terminal.screen).toContain("No accounts. Add one with /login.");
  await submit(page, "/logout");
  await expect(page.locator('[data-settings-section="/settings/providers"]')).toHaveAttribute("aria-current", "page");
  expect(shared.model.requests).toHaveLength(1);
});

for (const command of ["/quit", "/exit"]) {
  test("CMD-58: " + command + " retires the CLI server and the picker drops its live row", async ({ shared }) => {
    shared.startCLI();
    const { terminal, pid, session } = await shared.attach();
    const { page } = await shared.open();
    const { dialog: picker, row } = await findExisting(page, session, "Running");
    const release = shared.model.pause({ text: "Starting a review." });
    try {
      if (command === "/exit") {
        terminal.prompt("Check the orchard.");
        await expect.poll(terminal.screen).toContain("Starting a review.");
      }
      terminal.prompt(command + " ");
      await expect.poll(() => existsSync(join(shared.home, ".agents", "serve", pid + ".sock"))).toBe(false);
      await picker.getByRole("button", { name: "Refresh" }).click();
      if (command === "/quit") {
        await expect(row).toHaveCount(0);
        await expect.poll(() => invoke(page, "cli_sessions", { host: null })).toEqual([]);
      } else {
        await expect(row).not.toContainText("Running");
      }
    } finally {
      release();
    }
    expect(shared.model.requests).toHaveLength(command === "/quit" ? 0 : 1);
  });
}

for (const action of ["export", "current", "fresh", "exit", "keyboard export", "3", "Escape"]) {
  test("CMD-29: review a read-only plan and choose " + action, async ({ shared }) => {
    const dir = join(shared.home, ".agents", "prompts");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "plan.md"), "Please plan for $ARGUMENTS via marker-384.");
    const { page, server } = await openSource(shared);
    if (action === "export") {
      shared.model.replies.push({
        tool: {
          id: "write",
          name: "Write",
          input: { file_path: join(shared.cwd, "premature.md"), content: "Not yet." },
        },
      });
    }
    const plan = "# Orchard\nInspect pears.";
    shared.model.replies.push(
      { tool: { id: "review", name: "ExitPlanMode", input: { plan } } },
      { text: "Review my plan." },
    );
    await submit(page, "/plan inspect orchard");
    await expect(replies(page).last()).toContainText("Review my plan.");
    expect(JSON.stringify(shared.model.requests[1]!.messages.at(-1))).toContain(
      "Please plan for inspect orchard via marker-384.",
    );
    if (action === "export") {
      expect(existsSync(join(shared.cwd, "premature.md"))).toBe(false);
      expect(shared.model.received("Plan mode blocks Write")).toBe(true);
    }
    await expect.poll(server.terminal.screen).toContain("Plan ready");
    const panel = await open(page, "/plan");
    await expect(panel).toContainText(plan);
    for (const name of [
      "Start fresh and implement",
      "Implement in this session",
      "Export to a file",
      "Exit plan mode",
    ]) {
      await expect(panel.getByRole("button", { name, exact: true })).toBeVisible();
    }
    if (action === "export") {
      await panel.getByRole("button", { name: "Done", exact: true }).click();
      const existing = join(shared.cwd, "old.md");
      writeFileSync(existing, "Keep this.");
      await submit(page, "/plan export old.md");
      await expect(chat(page).getByRole("alert")).toContainText("Cannot export to");
      await expect(chat(page).getByRole("alert")).toContainText("/plan export <file> writes it elsewhere.");
      expect(readFileSync(existing, "utf8")).toBe("Keep this.");
      await expect(input(page)).toHaveValue("/plan export old.md");
      const done = await open(page, "/plan export fresh.md");
      await expect(done).toContainText("Exported to");
      expect(readFileSync(join(shared.cwd, "fresh.md"), "utf8")).toBe(plan + "\n");
    } else if (action === "keyboard export") {
      await page.keyboard.press("2");
      await expect(panel).toContainText("Exported to");
      expect(readFileSync(join(shared.cwd, "ORCHARD_PLAN.md"), "utf8")).toBe(plan + "\n");
    } else if (action === "3" || action === "Escape") {
      await page.keyboard.press(action);
      await expect(panel).toContainText("Still planning. Say what to change.");
    } else if (action === "exit") {
      await panel.getByRole("button", { name: "Exit plan mode" }).click();
      await expect(panel).toContainText("Plan mode off.");
      await page.keyboard.press("Escape");
      await submit(page, "/plan implement-here");
      await expect(chat(page).getByRole("alert")).toContainText("There is no finished plan yet.");
    } else {
      shared.model.replies.push({ text: "Orchard inspected." });
      if (action === "current") await panel.getByRole("button", { name: "Implement in this session" }).click();
      else {
        const start = panel.getByRole("button", { name: "Start", exact: true });
        await page.keyboard.press("1");
        await expect(start).toBeFocused();
        await page.keyboard.press("Escape");
        const fresh = panel.getByRole("button", { name: "Start fresh and implement", exact: true });
        await expect(fresh).toBeFocused();
        await page.keyboard.press("ArrowDown");
        await expect(panel.getByRole("button", { name: "Export to a file" })).toBeFocused();
        await page.keyboard.press("ArrowUp");
        await page.keyboard.press("Enter");
        await expect(start).toBeFocused();
        await page.keyboard.press("ArrowUp");
        const effort = panel.getByRole("button", { name: /^Effort:/ });
        await expect(effort).toBeFocused();
        const level = await effort.textContent();
        await page.keyboard.press("ArrowRight");
        await expect(effort).not.toHaveText(level!);
        await page.keyboard.press("ArrowLeft");
        await expect(effort).toHaveText(level!);
        await page.keyboard.press("ArrowUp");
        await page.keyboard.press("Enter");
        await expect(panel).toContainText("Choose model");
        await page.keyboard.press("ArrowDown");
        await page.keyboard.press("Enter");
        await expect(panel.getByRole("button", { name: /^Model:/ })).toBeFocused();
        await page.keyboard.press("ArrowDown");
        await page.keyboard.press("ArrowDown");
        await page.keyboard.press("Enter");
      }
      await expect(replies(page).last()).toContainText("Orchard inspected.");
      const body = JSON.stringify(shared.model.requests.at(-1)!.messages);
      expect(body).toContain("Implement this plan:");
      expect(body).toContain("Inspect pears.");
      expect(body.includes("Keep the original conversation.")).toBe(action === "current");
    }
    expect(shared.model.requests).toHaveLength(["current", "fresh", "export"].includes(action) ? 4 : 3);
  });
}

test("CMD-51 and CMD-52: select an account for the session, cancel removal and remove only the chosen name", async ({
  shared,
}) => {
  const path = join(shared.home, ".agents", "accounts.json");
  const users = ["orchard-one", "orchard-two"].map((name) => ({ name, type: "api_key", key: "fake-local-" + name }));
  writeFileSync(path, JSON.stringify({ fixture: users }), { mode: 0o600 });
  const { page, server } = await openSource(shared);
  const accounts = await open(page, "/account");
  await expect(accounts).toContainText("orchard-one");
  await accounts.getByRole("button", { name: /orchard-two/ }).click();
  await expect(accounts).toContainText("This session uses fixture account orchard-two.");
  await page.keyboard.press("Escape");
  expect(readSettings(shared.home).default_accounts?.fixture).toBeUndefined();
  server.terminal.prompt("/logout ");
  await expect.poll(server.terminal.screen).toContain("Remove account");
  server.terminal.key("Esc");
  expect(JSON.parse(readFileSync(path, "utf8"))).toEqual({ fixture: users });
  server.terminal.prompt("/logout ");
  server.terminal.send({ input: { type: "paste", text: "orchard-one" } });
  server.terminal.key("Enter");
  await expect.poll(() => JSON.parse(readFileSync(path, "utf8"))).toEqual({ fixture: [users[1]] });
  await expect.poll(server.terminal.screen).toContain("Removed orchard-one.");
  const kept = await open(page, "/account");
  await expect(kept).toContainText("orchard-two");
  await expect(kept).not.toContainText("orchard-one");
  expect(shared.model.requests).toHaveLength(1);
});

test("JRN-07 /usage agrees with the CLI journal for a tool and three requests", async ({ shared }) => {
  test.skip(process.platform === "win32", "The local timer uses sleep.");
  const { page, server } = await openSource(shared);
  shared.model.replies.push(
    { tool: { id: "timer", name: "Bash", input: { command: "sleep 0.2", description: "Wait briefly" } } },
    { text: "Timer done.", cacheRead: 30, cacheWrite: 20 },
  );
  await submit(page, "Wait briefly.");
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  await expect(replies(page).last()).toContainText("Timer done.");
  await submit(page, "/usage ");
  const usage = dialog(page, "/usage");
  await expect(usage).toContainText("Session · 380 tokens · cost unavailable");
  await expect(usage).toContainText("fixture/first · ↑300 ↓30 cache 30");
  const journal = readFileSync(join(shared.home, ".agents", "sessions", server.session + ".jsonl"), "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  const requests = journal.filter((record) => record.type === "usage");
  expect(requests).toHaveLength(3);
  expect(requests[2]).toHaveProperty("account");
  expect(requests[2]).toMatchObject({
    model: "fixture/first",
    input: 100,
    output: 10,
    cache_read: 30,
    cache_write: 20,
  });
  const time = (kind: string) => {
    const entries = journal.filter((record) => record.type === kind);
    expect(entries.length).toBeGreaterThan(0);
    for (const entry of entries) expect(entry.timestamp).toBeGreaterThan(0);
    const ms = entries.reduce((sum, entry) => sum + entry.ms, 0);
    expect(ms).toBeGreaterThan(100);
    return ms < 1000 ? ms + "ms" : (ms / 1000).toFixed(3) + "s";
  };
  await expect(usage).toContainText("Task time: " + time("spent") + " · Tool time: " + time("tool_time"));
});
