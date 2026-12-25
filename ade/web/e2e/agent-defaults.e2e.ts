import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

async function open(
  launch: Launch,
  initial: Record<string, unknown> = {},
  accounts?: Record<string, { name: string }[]>,
) {
  const home = newHome();
  const path = join(home, ".agents", "settings.json");
  mkdirSync(join(home, ".agents", "cache"), { recursive: true });
  writeFileSync(path, JSON.stringify({ ...initial, future: { keep: true } }));
  if (accounts) writeFileSync(join(home, ".agents", "accounts.json"), JSON.stringify(accounts), { mode: 0o600 });
  writeFileSync(
    join(home, ".agents", "cache", "models.json"),
    JSON.stringify([{ provider: "fixture", id: "fixture/limited", efforts: ["none", "medium", "high"] }]),
  );
  seedIndex(home, [{ id: "s", title: "Test", cwd: home, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "s");
  await page.keyboard.press("ControlOrMeta+Comma");
  const nav = page.getByRole("navigation", { name: "Settings pages" });
  const go = (name: string) => nav.getByRole("button", { name, exact: true }).click();
  const read = () => JSON.parse(readFileSync(path, "utf8"));
  const combo = (name: string) => page.getByRole("combobox", { name, exact: true });
  const choose = async (name: string, value: string) => {
    await combo(name).click();
    await page.getByRole("option", { name: value, exact: true }).click();
  };
  const model = async (name: string, value: string) => {
    await page.getByLabel(name, { exact: true }).fill(value);
    await page.getByRole("button", { name: "Save " + name, exact: true }).click();
  };
  return { app, page, go, read, combo, choose, model };
}
test("SET-02, SET-03, SET-06–08, SET-12 and SET-13: device defaults, effort list and Anthropic options", async ({
  launch,
}) => {
  const { app, page, go, read, combo, choose, model } = await open(launch);
  await go("Providers");
  await expect(page.getByLabel("Default model", { exact: true })).toHaveValue("claude-opus-5-5");
  await expect(combo("Generation speed")).toContainText("standard");
  await expect(combo("Prompt cache lifetime")).toContainText("5m");
  const threads = page.getByRole("switch", { name: "Message threads" });
  await expect(threads).toBeChecked();
  await threads.click();
  await expect.poll(() => read().message_threads).toBe(false);
  await choose("Generation speed", "ultrafast");
  await expect.poll(() => read().speed).toBe("ultrafast");
  await choose("Prompt cache lifetime", "1h");
  await expect.poll(() => read().cache_ttl).toBe("1h");
  await model("Image model", "openai-codex/gpt-image-2");
  await expect.poll(() => read().image_model).toBe("openai-codex/gpt-image-2");
  await model("Small model", "fixture/summary");
  await expect.poll(() => read().small_model).toBe("fixture/summary");
  await model("Default model", "fixture/limited");
  await expect.poll(() => read().model).toBe("fixture/limited");
  await go("Chat");
  await expect(combo("Thinking")).toContainText("high");
  await combo("Thinking").click();
  for (const option of ["low", "max", "minimal", "xhigh"])
    await expect(page.getByRole("option", { name: option, exact: true })).toBeDisabled();
  await page.getByRole("option", { name: "off", exact: true }).click();
  await expect.poll(() => read().thinking).toBe("off");
  await go("Providers");
  await expect(threads).not.toBeChecked();
  expect(read().future).toEqual({ keep: true });
  await app.quit();
});
test("SET-02 and SET-03: CLI pins protect the model and effort settings", async ({ launch }) => {
  const { app, page, go, read, combo } = await open(launch, {
    model: "fixture/first",
    default_model: "fixture/limited",
    default_thinking: "medium",
  });
  await go("Providers");
  await expect(page.getByLabel("Default model", { exact: true })).toBeDisabled();
  await go("Chat");
  await expect(combo("Thinking")).toContainText("medium");
  await expect(combo("Thinking")).toBeDisabled();
  await expect(
    invoke(page, "provider_routing", { change: { type: "preference", key: "model", value: "other" } }),
  ).rejects.toThrow(/pinned/);
  expect(read().model).toBe("fixture/first");
  await app.quit();
});
test("SET-09, SET-10 and SET-11: permission defaults, reviewer and rule edits preserve other groups", async ({
  launch,
}) => {
  const { app, page, go, read, combo, choose, model } = await open(launch, {
    permissions: { deny: ["Read(.env*)"], ask: ["Bash(cargo *)"] },
  });
  await go("Tools");
  await expect(combo("Permission mode")).toContainText("ask");
  await choose("Permission mode", "full access");
  const confirm = page.getByRole("dialog", { name: "Allow full access?" });
  await confirm.getByRole("button", { name: "Cancel" }).click();
  expect(read().permission_mode).toBeUndefined();
  await choose("Permission mode", "full access");
  await confirm.getByRole("button", { name: "Allow full access" }).click();
  await expect.poll(() => read().permission_mode).toBe("full access");
  for (const value of ["accept edits", "auto", "ask"]) {
    await choose("Permission mode", value);
    await expect.poll(() => read().permission_mode).toBe(value);
  }
  await model("Reviewer model", "fixture/review");
  await expect.poll(() => read().reviewer_model).toBe("fixture/review");
  await choose("Rule action", "allow");
  const field = page.getByLabel("Tool rule", { exact: true });
  const add = page.getByRole("button", { name: "Add allow rule" });
  await field.fill("Bash(");
  await add.click();
  await expect(page.getByRole("alert").filter({ hasText: "Tool(pattern)" })).toBeVisible();
  expect(read().permissions.allow).toBeUndefined();
  await field.fill("Bash(cargo test*)");
  await add.click();
  await expect.poll(() => read().permissions.allow).toEqual(["Bash(cargo test*)"]);
  await page.getByRole("button", { name: "Remove allow Bash(cargo test*)" }).click();
  await page.getByRole("button", { name: "Remove rule", exact: true }).click();
  await expect.poll(() => read().permissions).toEqual({ deny: ["Read(.env*)"], ask: ["Bash(cargo *)"], allow: [] });
  for (const [action, kept] of [
    ["ask", "Bash(cargo *)"],
    ["deny", "Read(.env*)"],
  ] as const) {
    await choose("Rule action", action);
    await field.fill("Edit(secrets/**)");
    await page.getByRole("button", { name: `Add ${action} rule` }).click();
    await expect.poll(() => read().permissions[action]).toEqual([kept, "Edit(secrets/**)"]);
    await page.getByRole("button", { name: `Remove ${action} Edit(secrets/**)` }).click();
    await page.getByRole("button", { name: "Remove rule", exact: true }).click();
    await expect.poll(() => read().permissions[action]).toEqual([kept]);
  }
  expect(read().future).toEqual({ keep: true });
  await app.quit();
});

test("SET-16–18, SET-27–29 and SET-51: compaction, response styles and old results", async ({ launch }) => {
  const { app, page, go, read, combo, choose, model } = await open(launch, { condense: { future: "retained" } });
  await go("Chat");
  const toggle = (name: string) => page.getByRole("switch", { name, exact: true });
  const auto = toggle("Automatic compaction"),
    advance = toggle("Prepare summaries in advance");
  await expect(auto).toBeChecked();
  await expect(advance).toBeChecked();
  await auto.click();
  await expect.poll(() => read().auto_compact).toBe(false);
  await expect(advance).toBeDisabled();
  await expect(advance).not.toBeChecked();
  await auto.click();
  await expect(advance).toBeEnabled();
  await expect(advance).toBeChecked();
  await advance.click();
  await expect.poll(() => read().precompute_compaction).toBe(false);
  const reserve = page.getByLabel("Reserved tokens", { exact: true });
  await expect(reserve).toHaveValue("16384");
  await reserve.fill("4095");
  await expect(page.getByRole("button", { name: "Save Reserved tokens" })).toBeDisabled();
  await model("Reserved tokens", "8192");
  await expect.poll(() => read().reserve_tokens).toBe(8192);
  await toggle("Condense old tool results").click();
  await expect.poll(() => read().condense).toEqual({ future: "retained", enabled: false });
  await expect(combo("Ponytail")).toContainText("full");
  await expect(combo("Caveman")).toContainText("off");
  await expect(combo("Output style")).toContainText("default");
  await choose("Ponytail", "lite");
  await choose("Caveman", "wenyan");
  await choose("Output style", "Learning");
  await expect
    .poll(read)
    .toMatchObject({ ponytail: "lite", caveman: "wenyan", output_style: "Learning", future: { keep: true } });
  await app.quit();
});

test("SET-31 and SET-32: shell environment and rtk save separately", async ({ launch }) => {
  const { app, page, go, read, combo, choose } = await open(launch);
  await go("General");
  // Windows has no login shell to read variables from: the page offers the shell of the commands in its place.
  const windows = process.platform === "win32";
  const login = page.getByRole("switch", { name: "Load login shell environment" });
  const shell = windows ? combo("Windows command shell") : login;
  await expect(shell).toBeDisabled();
  await expect(login).toHaveCount(windows ? 0 : 1);
  await page.getByRole("tab", { name: "This device" }).click();
  if (windows) await choose("Windows command shell", "powershell");
  else {
    await expect(shell).toBeChecked();
    await shell.click();
  }
  const saved = windows ? { shell: "powershell" } : { shell_snapshot: false };
  await expect.poll(read).toMatchObject(saved);
  await go("Labs");
  const rtk = page.getByRole("switch", { name: "Reduce Bash output with rtk" });
  await expect(rtk).toBeChecked();
  await rtk.click();
  await expect.poll(read).toMatchObject({ ...saved, rtk: false });
  await app.quit();
});

test("SET-33–36: provider search limit, sources, memory and independent exclusions", async ({ launch }) => {
  const { app, page, go, read, combo, choose, model } = await open(launch);
  await go("Tools");
  const queries = page.getByLabel("Searches per request", { exact: true });
  await queries.fill("0");
  await expect(page.getByRole("button", { name: "Save Searches per request" })).toBeDisabled();
  await model("Searches per request", "5");
  await expect.poll(() => read().web_search_max_uses).toBe(5);
  await model("Searches per request", "");
  await expect.poll(() => read().web_search_max_uses).toBeNull();
  await expect(combo("Context source")).toContainText("both");
  for (const name of [".agents", ".claude", "both"]) {
    await choose("Context source", name);
    await expect.poll(() => read().context_source).toBe(name);
  }
  const memory = page.getByRole("switch", { name: "Memory mode", exact: true });
  await expect(memory).toBeChecked();
  await memory.click();
  await expect.poll(() => read().memory_mode).toBe(false);
  for (const [name, pattern] of [
    ["Instruction exclusions", "docs/**"],
    ["CLAUDE.md exclusions", "/tmp/project/CLAUDE.md"],
  ] as const) {
    await page.getByLabel(name, { exact: true }).fill(pattern);
    await page.getByRole("button", { name: "Add to " + name, exact: true }).click();
    await expect(page.getByRole("button", { name: "Remove " + pattern + " from " + name, exact: true })).toBeVisible();
  }
  expect(read()).toMatchObject({ instruction_excludes: ["docs/**"], claudeMdExcludes: ["/tmp/project/CLAUDE.md"] });
  await page.getByRole("button", { name: "Remove docs/** from Instruction exclusions" }).click();
  await expect.poll(read).toMatchObject({ instruction_excludes: [], claudeMdExcludes: ["/tmp/project/CLAUDE.md"] });
  await app.quit();
});

test("SET-16 and SET-34: Polish and CLI search terms focus the translated sections", async ({ launch }) => {
  const { app, page, go, choose } = await open(launch);
  await go("General");
  await page.getByRole("tab", { name: "This device" }).click();
  await choose("Language", "Polski");
  const search = page.getByRole("combobox", { name: "Szukaj w ustawieniach" });
  for (const [query, target, title] of [
    ["kompakcja", "agent-compaction", "Zarządzanie kontekstem"],
    ["claudeMdExcludes", "agent-memory", "Instrukcje i pamięć"],
    ["shell_snapshot", "agent-shell", "Środowisko powłoki"],
    ["rtk", "agent-rtk", "Wynik polecenia"],
  ] as const) {
    await search.fill(query);
    await page.locator('[id^="settings-search-result-"][id$="-' + target + '"]').click();
    const section = page.locator("#" + target);
    await expect(section).toBeFocused();
    await expect(section).toContainText(title);
  }
  await app.quit();
});

test("SET-42 and SET-52: session cleanup is opt-in and children have separate limits", async ({ launch }) => {
  const { app, page, go, read, combo, choose, model } = await open(launch, { subagents: { extra: true } });
  await go("Threads");
  const period = "Delete inactive sessions after";
  await expect(combo(period)).toContainText("never");
  await choose(period, "7d");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(read().prune_sessions).toBeUndefined();
  await choose(period, "7d");
  await page.getByRole("button", { name: "Enable deletion", exact: true }).click();
  await expect.poll(() => read().prune_sessions).toBe("7d");
  await choose(period, "never");
  await expect.poll(() => read().prune_sessions).toBe("never");
  await go("Chat");
  const input = (name: string) => page.getByLabel(name, { exact: true });
  await expect(input("Foreground concurrency")).toHaveValue("4");
  await expect(input("Running children per session")).toHaveValue("unlimited");
  await expect(input("Sessions started on this machine")).toHaveValue("unlimited");
  await expect(combo("Implementation effort")).toContainText("medium");
  await model("Foreground concurrency", "3");
  await model("Running children per session", "2");
  await model("Sessions started on this machine", "3");
  await choose("Implementation effort", "high");
  await model("Subagent model", "fixture/child");
  await expect
    .poll(() => read().subagents)
    .toEqual({
      extra: true,
      concurrency: 3,
      max_running: 2,
      max_sessions: 3,
      implementation_effort: "high",
      model: "fixture/child",
    });
  await model("Running children per session", "unlimited");
  await expect.poll(() => read().subagents.max_running).toBe("unlimited");
  await app.quit();
});
test("SET-53 and SET-38: choose an account and fallback, write Headroom values without reading them back", async ({
  launch,
}) => {
  const { app, page, go, read, combo, choose, model } = await open(
    launch,
    { accounts: { extra: true }, headroom_env: { HEADROOM_TEST: "private-1188" } },
    { fixture: [{ name: "one" }, { name: "two" }] },
  );
  await go("Providers");
  await page.getByRole("button", { name: /^agent serve/ }).click();
  const threshold = "Switch accounts at (%)";
  await expect(page.getByLabel(threshold, { exact: true })).toHaveValue("90");
  await page.getByLabel(threshold, { exact: true }).fill("101");
  await expect(page.getByRole("button", { name: "Save " + threshold, exact: true })).toBeDisabled();
  await model(threshold, "0");
  const policy = "All accounts over the limit";
  await expect(combo(policy)).toContainText("least-used");
  await choose(policy, "block");
  await expect.poll(() => read().accounts.when_all_over_limit).toBe("block");
  await choose(policy, "other-provider");
  await model("Fallback model", "fixture/target");
  await choose("Default account for fixture", "two");
  await expect
    .poll(() => read().accounts)
    .toEqual({
      extra: true,
      default: { fixture: "two" },
      switch_at_percent: 0,
      when_all_over_limit: "other-provider",
      fallback_model: "fixture/target",
    });
  await choose("Default account for fixture", "Account order");
  await expect.poll(() => read().accounts.default?.fixture).toBeUndefined();
  const key = page.getByLabel("Variable name", { exact: true });
  const value = page.getByLabel("New variable value", { exact: true });
  const add = page.getByRole("button", { name: "Add variable", exact: true });
  await key.fill("HEADROOM_PORT");
  await expect(add).toBeDisabled();
  await key.fill("HEADROOM_TOOL_SEARCH");
  await value.fill("1");
  await add.click();
  await expect(value).toHaveValue("");
  await expect.poll(() => read().headroom_env.HEADROOM_TOOL_SEARCH).toBe("1");
  const view = await invoke(page, "provider_routing", { change: null });
  expect(JSON.stringify(view)).not.toContain("private-1188");
  await page.getByRole("button", { name: "Remove variable HEADROOM_TOOL_SEARCH" }).click();
  await expect.poll(() => read().headroom_env).toEqual({ HEADROOM_TEST: "private-1188" });
  expect(read().future).toEqual({ keep: true });
  await app.quit();
});
test("SET-47 and SET-50: save startup commands, disable a built-in server and add a language", async ({ launch }) => {
  const { app, page, go, read } = await open(launch);
  await go("Tools");
  await page.getByLabel("Start commands", { exact: true }).fill("echo fixture\nexit 1");
  await page.getByRole("button", { name: "Save hooks", exact: true }).click();
  await expect.poll(() => read().on_start).toEqual(["echo fixture", "exit 1"]);
  const checks = (language: string) => page.getByLabel(language + " checks", { exact: true });
  for (const name of ["typescript", "rust", "swift", "go", "python", "cpp", "php"])
    await expect(checks(name)).toBeChecked();
  await checks("rust").click();
  await expect.poll(() => read().lsp?.rust?.command).toBe("");
  // The file is written before the switch shows it.
  await expect(checks("rust")).not.toBeChecked();
  await checks("rust").click();
  await expect.poll(() => read().lsp?.rust).toBeUndefined();
  await page.getByRole("button", { name: "Add language", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Add a language server" });
  for (const [name, value] of [
    ["Language", "zig"],
    ["Command", "zls"],
    ["File extensions", "zig, zon"],
    ["Root markers", "build.zig"],
  ] as const)
    await dialog.getByLabel(name, { exact: true }).fill(value);
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => read().lsp.zig).toEqual({ command: "zls", extensions: ["zig", "zon"], roots: ["build.zig"] });
  await app.quit();
});

test("SET-20/21, SET-39–41, SET-43–46: terminal preferences are independent of ADE appearance", async ({ launch }) => {
  const { app, page, go, read, combo, choose } = await open(launch);
  const flag = async (name: string, key: string) => {
    const toggle = page.getByRole("switch", { name, exact: true });
    await expect(toggle).toBeChecked();
    await toggle.click();
    await expect.poll(() => read()[key]).toBe(false);
  };
  await go("General");
  await expect(page.getByRole("switch", { name: "Terminal notifications", exact: true })).toBeDisabled();
  await page.getByRole("tab", { name: "This device" }).click();
  await flag("Terminal notifications", "notifications");
  await flag("Terminal progress indicator", "progress_bar");
  await go("Appearance");
  await flag("Account beside the model", "footer_account");
  await flag("Session cost in the corner", "footer_cost");
  for (const [label, key, initial, value] of [
    ["Activity symbol", "working_animation", "flower", "diamond"],
    ["Terminal palette", "theme", "auto", "dark-daltonized"],
    ["Terminal code colors", "syntax_theme", "auto", "Dracula"],
    ["Group completed tools", "group_tools", "run", "turn"],
    ["Visible slash commands", "menu_rows", "6", "8"],
  ] as const) {
    await expect(combo(label)).toContainText(initial);
    await choose(label, value);
    await expect.poll(() => read()[key]).toBe(key === "menu_rows" ? 8 : value);
  }
  await go("General");
  await go("Appearance");
  await expect(combo("Terminal palette")).toContainText("dark-daltonized");
  expect(read().future).toEqual({ keep: true });
  await app.quit();
});
test("CMD-75 and CMD-78: the sandbox and the editing keys are the CLI's own settings", async ({ launch }) => {
  const { app, page, go, read, combo, choose } = await open(launch, { sandbox: { allow_domains: ["example.com"] } });
  await go("Tools");
  const network = page.getByRole("switch", { name: "Network in the sandbox" });
  if (process.platform === "win32") {
    await expect(combo("Shell sandbox")).toBeDisabled();
    await expect(page.getByText("Not available on Windows.")).toBeVisible();
  } else {
    await expect(combo("Shell sandbox")).toContainText("Off");
    await expect(network).toBeDisabled();
    await choose("Shell sandbox", "Read only");
    await expect.poll(() => read().sandbox.mode).toBe("read-only");
    const folder = page.getByLabel("Folder the sandbox may write", { exact: true });
    await expect(folder).toHaveCount(0);
    await choose("Shell sandbox", "Write in the project only");
    await expect.poll(() => read().sandbox.mode).toBe("workspace-write");
    await network.click();
    await expect.poll(() => read().sandbox.network).toBe(true);
    await folder.fill("~/shared");
    await page.getByRole("button", { name: "Add folder" }).click();
    await expect.poll(() => read().sandbox.allow_write).toHaveLength(1);
    await page.getByRole("button", { name: /^Remove .*shared$/ }).click();
    await expect.poll(() => read().sandbox.allow_write ?? []).toEqual([]);
    expect(read().sandbox.allow_domains).toEqual(["example.com"]);
    await choose("Shell sandbox", "Off");
    await expect.poll(() => read().sandbox.mode).toBe("off");
  }
  await go("Chat");
  await expect(combo("Editing keys")).toContainText("normal");
  await choose("Editing keys", "vim");
  await expect.poll(() => read().editor_mode).toBe("vim");
  expect(read().future).toEqual({ keep: true });
  await app.quit();
});
