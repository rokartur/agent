import { execFileSync } from "node:child_process";
import { once } from "node:events";
import {
  appendFileSync,
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import {
  enableThreadWindows,
  expect,
  invoke,
  launchAgain,
  newHome,
  pageTargets,
  poppedTab,
  readIndex,
  readSession,
  seedIndex,
  seedSession,
  show,
  test,
  type Launch,
} from "./app";
import { onTestVolume } from "./migration-volume";

const fixtures = join(import.meta.dirname, "../../tests/fixtures/store");

test("a long Unix home keeps single-instance handoff and session storage through restart", async ({ launch }) => {
  test.skip(process.platform === "win32", "Unix socket path length regression");
  const home = join(newHome(), "A long application support folder ".repeat(3) + "with spaces");
  mkdirSync(home);
  expect(Buffer.byteLength(home)).toBeGreaterThan(108);
  seedIndex(home, [{ id: "unicode", title: "Long workspace", updated: 1, cwd: home, command: [] }]);
  const app = await launch(home, {}, { inheritEnv: false });
  await show(app.page, "/about");
  await expect(app.page.getByRole("heading", { level: 1 })).toBeVisible();
  const url = "agent://new?prompt=fixture+only";
  expect(await launchAgain(home, [url])).toBe(0);
  await expect.poll(() => invoke(app.page, "desktop_take_links")).toEqual([url]);
  expect(await invoke(app.page, "desktop_take_links")).toEqual([]);
  expect(await app.quit()).toBe(0);
  const reopened = await launch(home, {}, { inheritEnv: false });
  await expect(invoke(reopened.page, "sessions")).resolves.toContainEqual(
    expect.objectContaining({ id: "unicode", title: "Long workspace" }),
  );
  expect(await reopened.quit()).toBe(0);
});

test("the appearance kept by Agent 0.1.138 shows, and a choice made here wins over it", async ({ launch }) => {
  const home = newHome();
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(join(home, ".agents", "app", "settings.json"), '{ "appearance": "dark" }');
  const app = await launch(home);
  const root = app.page.locator("html");
  await app.page.emulateMedia({ colorScheme: "light" });
  await expect(root).toHaveAttribute("data-theme", "dark");
  await show(app.page, "/settings/appearance");
  const scheme = app.page.getByRole("group", { name: "Color scheme", exact: true });
  await scheme.getByRole("button", { name: "Light" }).click();
  await expect(root).toHaveAttribute("data-theme", "light");
  await app.page.reload();
  await expect(root).toHaveAttribute("data-theme", "light");
  await app.quit();
});

/** A successful quit can close CDP before Playwright gets the key-up or mouse-up acknowledgement. */
async function expectQuit(app: Awaited<ReturnType<Launch>>, action: () => Promise<void>) {
  const exited = once(app.process, "exit");
  await action().catch((error: unknown) => {
    if (!(error instanceof Error && error.message.includes("Target page, context or browser has been closed"))) {
      throw error;
    }
  });
  expect(await exited).toEqual([0, null]);
}

// This additional release test mounts a bounded, private macOS disk image.
// The normal suite covers injected write errors without mounting anything.
if (process.env.ADE_TEST_FULL_DISK === "hfs") {
  test("a full test volume preserves the file, recovery draft and settings and allows a retry", async ({ launch }) => {
    const home = newHome();
    await onTestVolume(home, async (root, fill, release) => {
      const cwd = join(root, "repo");
      mkdirSync(cwd);
      execFileSync("git", ["init", "-q"], { cwd });
      const id = "limited";
      const path = "notes.txt";
      const notes = join(cwd, path);
      const settings = join(root, "settings.json");
      writeFileSync(notes, "original\n");
      writeFileSync(settings, '{"future":{"kept":true},"hibernate_minutes":75}');
      seedIndex(home, [{ id, cwd, title: "Test", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
      const app = await launch(home, {}, { inheritEnv: false });
      try {
        await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", id);
        const minutes = (value: number) =>
          invoke(app.page, "set_setting", { project: null, path: ["hibernate_minutes"], value });
        const copy = (expected: unknown, text: string) =>
          invoke(app.page, "save_editor_draft", { id, path, expected, text });
        const write = (current: unknown) =>
          invoke(app.page, "write_text_file", {
            id,
            path,
            expected: "original\n",
            text: "edited\n",
            revision: current,
          });
        await minutes(80);
        const previous = readFileSync(settings);
        const revision = await copy(null, "old draft");
        fill();
        try {
          for (const save of [() => minutes(90), () => copy(revision, "new draft"), () => write(revision)]) {
            await expect(save()).rejects.toThrow(/os error 28|no space left|disk space/i);
          }
          expect(readFileSync(notes, "utf8")).toBe("original\n");
          expect(readFileSync(settings)).toEqual(previous);
          expect(await invoke(app.page, "read_editor_draft", { id, path })).toEqual({ revision, text: "old draft" });
        } finally {
          release();
        }
        await minutes(90);
        await write(await copy(revision, "new draft"));
        expect(readFileSync(notes, "utf8")).toBe("edited\n");
        expect(JSON.parse(readFileSync(settings, "utf8"))).toEqual({ future: { kept: true }, hibernate_minutes: 90 });
      } finally {
        await app.quit();
      }
      const next = await launch(home, {}, { inheritEnv: false });
      try {
        expect(await invoke(next.page, "read_editor_draft", { id, path })).toMatchObject({ text: "new draft" });
        expect(readFileSync(notes, "utf8")).toBe("edited\n");
        expect(JSON.parse(readFileSync(settings, "utf8")).hibernate_minutes).toBe(90);
      } finally {
        await next.quit();
      }
    });
  });
}

test("switching sessions during a reply keeps the stream and the new draft separate after restart", async ({
  launch,
}) => {
  const home = newHome();
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "stream", title: "Streaming", cwd: home, command, updated: 2 },
    { id: "other", title: "Other", cwd: home, command, updated: 1 },
  ]);
  seedSession(home, "other", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier prompt", attachments: [] } }]);
  const first = await launch(home, { ADE_FAKE_CHUNKS: "20", ADE_FAKE_RATE: "8" }, { inheritEnv: false });
  const latest = (id: string) => readIndex(home).findLast((record) => record.id === id);
  const chat = first.page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "stream");
  const input = chat.getByRole("textbox", { name: "Message", exact: true });
  await input.fill("Only in the first session");
  await input.press("Enter");
  await expect(chat.locator('[data-row="text"]')).toContainText("chunk 0");
  await first.page.locator('[data-session="other"]').click();
  await expect(chat).toHaveAttribute("data-thread", "other");
  await expect(chat).toContainText("Earlier prompt");
  expect(latest("stream")?.working).toBe(true);
  await input.fill("Draft only in the second session");
  await expect.poll(() => latest("other")?.draft).toBe("Draft only in the second session");
  await expect.poll(() => latest("stream")?.working).toBe(false);
  await expect(chat).not.toContainText("chunk");
  await expect(input).toHaveValue("Draft only in the second session");
  expect(await first.quit()).toBe(0);

  const events = (id: string) => readSession(home, id).map((row) => row.event as { type: string; text?: string });
  const history = events("stream");
  expect(history.filter(({ type }) => type === "user").map((event) => event.text)).toEqual([
    "Only in the first session",
  ]);
  expect(history.filter(({ type }) => type === "turn_end")).toHaveLength(1);
  const text = history
    .filter(({ type }) => type === "agent_text")
    .map((event) => event.text)
    .join("");
  expect(text.trim()).toBe(Array.from({ length: 20 }, (_, i) => `chunk ${i}`).join(" "));
  expect(events("other").filter(({ type }) => ["user", "agent_text", "turn_end"].includes(type))).toEqual([
    { type: "user", text: "Earlier prompt", attachments: [] },
  ]);

  const next = await launch(home, {}, { inheritEnv: false });
  const reopened = next.page.getByTestId("chat");
  await next.page.locator('[data-session="other"]').click();
  await expect(reopened).toHaveAttribute("data-thread", "other");
  await expect(reopened.getByRole("textbox", { name: "Message", exact: true })).toHaveValue(
    "Draft only in the second session",
  );
  await expect(reopened).not.toContainText("chunk");
  await next.page.locator('[data-session="stream"]').click();
  await expect(reopened).toHaveAttribute("data-thread", "stream");
  await expect(reopened.locator('[data-row="text"]')).toContainText("chunk 19");
  await expect(reopened.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("");
  expect(await next.quit()).toBe(0);
});

test("a newer incompatible index entry stays authoritative across edits, compaction and restart", async ({
  launch,
}) => {
  const home = newHome();
  const command = [process.env.ADE_APP!, "--fake-agent"];
  const old = { id: "future", title: "Older metadata", cwd: home, command, updated: 1 };
  const current = { ...old, id: "current", title: "Editable", updated: 5 };
  const future = { ...old, section: "from-a-newer-release", draft: "newer metadata", config: { opaque: true } };
  const project = join(home, "project");
  mkdirSync(project);
  const projectEntry = { kind: "project", path: project, name: { localized: "newer" } };
  seedIndex(home, [old, { kind: "project", path: project, name: "Older" }, current, future, projectEntry]);
  seedSession(home, old.id, [{ seq: 0, at: 1, event: { type: "user", text: "previous", attachments: [] } }]);
  const transcript = join(home, ".agents", "app", "sessions", "future.log");
  const before = readFileSync(transcript);
  for (let run = 0; run < 2; run++) {
    const app = await launch(home, {}, { inheritEnv: false });
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", current.id);
    expect(await invoke(app.page, "sessions", {})).not.toContainEqual(expect.objectContaining({ id: old.id }));
    await expect(invoke(app.page, "rename_session", { id: old.id, title: "Do not replace" })).rejects.toThrow();
    await expect(invoke(app.page, "set_setting", { project, path: ["enter_sends"], value: false })).rejects.toThrow(
      /newer version/i,
    );
    for (let i = 0; i < 16; i++)
      await invoke(app.page, "rename_session", { id: current.id, title: `Round ${run}-${i}` });
    expect(await app.quit()).toBe(0);
    const records = readIndex(home);
    expect(records.length).toBeLessThan(16);
    expect(records.findLast((entry) => entry.id === current.id)?.title).toBe(`Round ${run}-15`);
    expect(records.findLast((entry) => entry.id === old.id)).toEqual(future);
    expect(records.findLast((entry) => entry.kind === "project" && entry.path === project)).toEqual(projectEntry);
    const indexBytes = readFileSync(join(home, ".agents", "app", "index.log"));
    for (const opaque of [future, projectEntry]) {
      expect(indexBytes.includes(Buffer.from(JSON.stringify(opaque)))).toBe(true);
    }
    expect(readFileSync(transcript)).toEqual(before);
  }
});

test("an unknown history cannot be resumed as an empty thread or overwritten by sending", async ({ launch }) => {
  const home = newHome();
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "current", cwd: home, command, title: "Current", updated: 2 },
    { id: "future", cwd: home, command, title: "From another version", updated: 1 },
    { id: "mixed", cwd: home, command, title: "With a readable prefix", updated: 0 },
    { id: "trailer", cwd: home, command, title: "Unrecognized trailer", updated: 0 },
  ]);
  seedSession(home, "future", [{ seq: 1, at: 1, event: { type: "future_event", body: { nested: true } } }]);
  const first = { seq: 0, at: 1, event: { type: "user", text: "Earlier prompt", attachments: [] } };
  seedSession(home, "mixed", [first, { seq: 1, at: 2, event: { type: "future_event", important: true } }]);
  const file = join(home, ".agents", "app", "sessions", "future.log");
  const mixed = join(home, ".agents", "app", "sessions", "mixed.log");
  const trailer = join(home, ".agents", "app", "sessions", "trailer.log");
  cpSync(mixed, trailer);
  appendFileSync(trailer, "new format trailer");
  const before = readFileSync(file);
  const prefix = readFileSync(mixed);
  const original = readFileSync(trailer);
  const app = await launch(home, {}, { inheritEnv: false });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "current");
  await expect(invoke(app.page, "session_records", { id: "future" })).rejects.toThrow(/compatible Agent/);
  await expect(invoke(app.page, "send_prompt", { id: "future", text: "A new turn", attachments: [] })).rejects.toThrow(
    /compatible Agent/,
  );
  expect(await invoke(app.page, "session_records", { id: "mixed" })).toMatchObject({ records: [first] });
  await expect(invoke(app.page, "send_prompt", { id: "mixed", text: "Another turn", attachments: [] })).rejects.toThrow(
    /compatible Agent/,
  );
  await expect(invoke(app.page, "send_prompt", { id: "trailer", text: "Attempt", attachments: [] })).rejects.toThrow(
    /compatible Agent/,
  );
  expect(readFileSync(file)).toEqual(before);
  expect(await app.quit()).toBe(0);
  expect(readFileSync(file)).toEqual(before);
  expect(readFileSync(mixed)).toEqual(prefix);
  expect(readFileSync(trailer)).toEqual(original);
  expect(existsSync(trailer + ".corrupt")).toBe(false);
});

test("settings mask environment values, reject malformed edits and keep the extended MCP entry", async ({ launch }) => {
  const home = newHome();
  const root = join(home, ".agents", "app");
  mkdirSync(root, { recursive: true });
  const path = join(root, "settings.json");
  const marker = "isolated-test-value";
  // Remote debugging disables stderr capture. Exercise diagnostics on an older
  // private log here. Native capture itself is covered in ade_core::log.
  const diagnosticMarker = "synthetic-old-log-value";
  writeFileSync(join(root, "ade.log"), `diagnostic fixture\nTEST_TOKEN=${diagnosticMarker}\n`, { mode: 0o600 });
  const server = {
    name: "test",
    type: "http",
    url: "https://example.invalid/tools",
    headers: [{ name: "Authorization", value: marker }],
    future: { fallback: [true, false] },
  };
  writeFileSync(path, JSON.stringify({ env: { TEST_TOKEN: marker }, mcp_servers: [server], future: { opaque: true } }));
  const app = await launch(home, {}, { inheritEnv: false });
  const project = null;
  for (const scope of [project, home]) {
    const view = await invoke(app.page, "settings_view", { project: scope });
    expect(JSON.stringify(view).includes(marker)).toBe(false);
    expect(JSON.stringify(view).includes(diagnosticMarker)).toBe(false);
    expect(JSON.stringify(view).includes("diagnostic fixture")).toBe(true);
  }
  const args = { project, path: ["env"] };
  const initial = readFileSync(path);
  await expect(invoke(app.page, "set_setting_text", { ...args, typed: "BROKEN" })).rejects.toThrow();
  expect(readFileSync(path).equals(initial)).toBe(true);
  await invoke(app.page, "set_setting_text", { ...args, typed: "TEST_TOKEN=[secret], EXTRA=one=two" });
  await invoke(app.page, "add_mcp_server", { project, name: server.name, target: server.url });
  const updated = JSON.parse(readFileSync(path, "utf8"));
  expect(updated.env.TEST_TOKEN === marker).toBe(true);
  expect(updated.env.EXTRA).toBe("one=two");
  expect(updated.future).toEqual({ opaque: true });
  expect(JSON.stringify(updated.mcp_servers[0].future)).toBe(JSON.stringify(server.future));
  expect(updated.mcp_servers[0].headers[0].value === marker).toBe(true);
  await expect(
    invoke(app.page, "add_mcp_server", { project, name: server.name, target: "https://other.invalid/tools" }),
  ).rejects.toThrow();
  expect(JSON.parse(readFileSync(path, "utf8")).mcp_servers[0].url).toBe(server.url);
  await app.page.keyboard.press("ControlOrMeta+Comma");
  const settings = app.page.getByRole("region", { name: "Settings" });
  await settings.getByRole("tab", { name: "This device" }).click();
  await settings.getByRole("button", { name: "Environment", exact: true }).click();
  const env = settings.getByLabel("Env", { exact: true });
  await expect(env).toHaveValue("EXTRA=[secret], TEST_TOKEN=[secret]");
  const changed = marker + "-changed";
  await env.fill(`EXTRA=[secret], TEST_TOKEN=${changed}`);
  expect(await env.getAttribute("type")).toBe("password");
  await env.press("Enter");
  await expect.poll(() => JSON.parse(readFileSync(path, "utf8")).env.TEST_TOKEN === changed).toBe(true);
  await expect.poll(async () => (await env.inputValue()).includes(marker)).toBe(false);
  expect(JSON.parse(readFileSync(path, "utf8")).env.EXTRA).toBe("one=two");
  const triage = (await invoke(app.page, "start_triage", { command: [process.env.ADE_APP!, "--fake-agent"] })) as {
    id: string;
    prompt: string;
  };
  await invoke(app.page, "send_prompt", { id: triage.id, text: triage.prompt, attachments: [] });
  const transcript = join(root, "sessions", `${triage.id}.log`);
  await expect.poll(() => existsSync(transcript) && readSession(home, triage.id).length > 0).toBe(true);
  const history = readFileSync(transcript);
  expect(history.includes(marker) || history.includes(diagnosticMarker)).toBe(false);
  expect(await app.quit()).toBe(0);
  expect(readFileSync(join(root, "ade.log"), "utf8").includes(marker)).toBe(false);
  const restarted = await launch(home, {}, { inheritEnv: false });
  expect(JSON.stringify(await invoke(restarted.page, "settings_view", { project })).includes(marker)).toBe(false);
  expect(await restarted.quit()).toBe(0);
});

test("a failed layout save restores the tab, keeps the window open and offers a retry", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    { id: "pop", cwd: home, title: "Changes", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const first = await launch(home, {}, { inheritEnv: false });
  await enableThreadWindows(first.page);
  const tab = first.page.locator('[data-tab="chat"]');
  await expect(tab).toHaveCount(1);
  const index = join(home, ".agents", "app", "index.log");
  renameSync(index, index + ".offline");
  try {
    await tab.click({ button: "right" });
    await first.page.getByRole("menuitem", { name: "Pop out" }).click();
    const alert = first.page.getByRole("alert").filter({ hasText: "Could not open a separate window" });
    await expect(alert).toBeVisible();
    await expect(tab).toHaveCount(1);
    expect(await pageTargets(first.port)).toHaveLength(1);
    await alert.getByRole("button", { name: "Dismiss" }).click();
    await first.page.locator('[data-tab="files"]').first().click();
    await first.page.keyboard.press("ControlOrMeta+q");
    await first.page.keyboard.press("ControlOrMeta+q");
    await expect(first.page.getByRole("alert").filter({ hasText: "Agent stayed open" })).toBeVisible();
    expect(first.process.exitCode).toBeNull();
  } finally {
    renameSync(index + ".offline", index);
  }
  const alert = first.page.getByRole("alert").filter({ hasText: "Agent stayed open" });
  await expectQuit(first, () => alert.getByRole("button", { name: "Retry" }).click());
  const saved = readIndex(home).findLast((record) => record.kind === "layout");
  expect(saved).toMatchObject({ dock: { version: 2, layout: { right: { node: { active: 1 } } } } });
});

test("a pop-out confirms the layout even when background save timers are suspended", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [
    { id: "pop", cwd: home, title: "Changes", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const first = await launch(home, {}, { inheritEnv: false });
  await enableThreadWindows(first.page);
  const tab = first.page.locator('[data-tab="chat"]');
  await expect(tab).toHaveCount(1);
  // Simulate a background CEF window whose deferred layout save does not run.
  await first.page.evaluate(() => {
    const timer = window.setTimeout.bind(window);
    window.setTimeout = ((fn: TimerHandler, delay?: number, ...args: unknown[]) =>
      timer(fn, delay === 300 ? 60_000 : delay, ...args)) as typeof window.setTimeout;
  });
  await tab.click({ button: "right" });
  await first.page.getByRole("menuitem", { name: "Pop out" }).click();
  await poppedTab(first.port, "chat", 2);
  await expect(tab).toHaveCount(0);
  const saved = readIndex(home).findLast((record) => record.kind === "layout");
  expect(saved).toMatchObject({ dock: { version: 2, layout: { center: { kind: "tabs", tabs: [] } } } });
  expect(await first.quit()).toBe(0);
  const next = await launch(home, {}, { inheritEnv: false });
  await expect(next.page.locator('[data-tab="chat"]')).toHaveCount(1);
  expect(await next.quit()).toBe(0);
});

test("shortcut edits and reset leave newer bindings intact across a restart", async ({ launch }) => {
  const home = newHome();
  const root = join(home, ".agents", "app");
  mkdirSync(root, { recursive: true });
  const file = join(root, "keybindings.json");
  const extras = {
    "ade::NewCommand": { sequence: ["ctrl-a", "ctrl-b"], scope: { file: "text" } },
    "ade::Other": ["secondary-b", "secondary-3"],
    "ade::CommandPalette": null,
  };
  const id = "ade::ToggleSidebar";
  writeFileSync(file, JSON.stringify({ ...extras, [id]: "secondary-shift-u" }));
  const first = await launch(home, {}, { inheritEnv: false });
  expect(await invoke(first.page, "keybindings")).toMatchObject({
    [id]: "secondary-shift-u",
    "ade::CommandPalette": null,
  });
  await invoke(first.page, "set_keybinding", { id, key: "secondary-shift-y", default: false });
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual({ ...extras, [id]: "secondary-shift-y" });
  await invoke(first.page, "set_keybinding", { id, key: null, default: true });
  expect(await first.quit()).toBe(0);
  const next = await launch(home, {}, { inheritEnv: false });
  expect(await invoke(next.page, "keybindings")).toEqual({ "ade::CommandPalette": null });
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual(extras);
  const newer = '{"version":99,"commands":{"ade::Other":["a"]}}';
  writeFileSync(file, newer);
  await expect(invoke(next.page, "set_keybinding", { id, key: null, default: true })).rejects.toThrow();
  expect(readFileSync(file, "utf8")).toBe(newer);
  expect(await next.quit()).toBe(0);
});

async function openNotes(launch: Launch, home: string) {
  const app = await launch(home, {}, { inheritEnv: false });
  await app.page.locator('[data-tab="files"]').first().click();
  const files = app.page.getByTestId("files");
  await files.getByRole("treeitem", { name: /notes\.txt/ }).click();
  const editor = files.locator(".cm-content");
  await expect(editor).toBeVisible();
  return { ...app, files, editor };
}

test("a read-only file and settings refuse writes and the draft can be saved after restart", async ({ launch }) => {
  test.skip(process.platform === "win32" || process.getuid?.() === 0, "This probe needs POSIX file permissions.");
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q"], { cwd });
  seedIndex(home, [{ id: "edit", cwd, title: "Changes", updated: 1, command: [] }]);
  const path = join(cwd, "notes.txt");
  const settings = join(home, ".agents", "app", "settings.json");
  const original = '{"hibernate_minutes":75,"future":{"custom":true}}';
  writeFileSync(path, "initial\n", { mode: 0o400 });
  writeFileSync(settings, original, { mode: 0o400 });
  const first = await openNotes(launch, home);
  const edit = { project: null, path: ["hibernate_minutes"], value: 90 };
  await first.editor.click();
  await first.page.keyboard.press("ControlOrMeta+End");
  await first.page.keyboard.insertText("retry");
  await expect(first.files.getByRole("alert")).toContainText(/unchanged/i);
  expect(readFileSync(path, "utf8")).toBe("initial\n");
  await expect(invoke(first.page, "set_setting", edit)).rejects.toThrow(/unchanged/i);
  expect(readFileSync(settings, "utf8")).toBe(original);
  expect(await first.quit()).toBe(0);

  chmodSync(path, 0o600);
  chmodSync(settings, 0o600);
  const after = await openNotes(launch, home);
  await expect(after.files.getByRole("alert")).toContainText(/recover/i);
  await expect(after.editor).toContainText("retry");
  await after.files.getByRole("button", { name: "Keep mine" }).click();
  await expect(after.files.getByText("Saved", { exact: true })).toBeVisible();
  await invoke(after.page, "set_setting", edit);
  expect(await after.quit()).toBe(0);
  expect(readFileSync(path, "utf8")).toBe("initial\nretry");
  expect(JSON.parse(readFileSync(settings, "utf8"))).toEqual({ hibernate_minutes: 90, future: { custom: true } });
});

test("two tabs on one file preserve the newer draft even if Keep mine is clicked in the older tab", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q"], { cwd });
  const path = "notes.txt";
  const file = join(cwd, path);
  writeFileSync(file, "saved");
  seedIndex(home, [{ id: "edit", cwd, title: "Changes", updated: 1, command: [] }]);
  const app = await launch(home, {}, { inheritEnv: false });
  const { page } = app;
  const args = { id: "edit", path };
  await invoke(page, "save_editor_draft", { ...args, expected: null, text: "previous draft" });
  const original = page.locator('[data-tab="files"]');
  await original.click();
  const first = page.locator('[data-tab-content="files"]');
  const entry = first.getByRole("treeitem", { name: /notes\.txt/ });
  await entry.click();
  await expect(first.locator(".cm-content")).toHaveText("previous draft");
  await entry.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Open in new tab" }).click();
  const added = page.locator('[data-tab^="file:"]');
  const second = page.locator('[data-tab-content^="file:"]');
  const editor = second.locator(".cm-content");
  await expect(added).toHaveCount(1);
  await expect(editor).toHaveText("previous draft");
  await editor.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText(" from tab two");
  const read = () => invoke(page, "read_editor_draft", args);
  await expect.poll(read).toMatchObject({ text: "previous draft from tab two" });
  const newer = await read();
  await original.click();
  await expect(first.locator(".cm-content")).toHaveText("previous draft");
  await first.getByRole("button", { name: "Keep mine" }).click();
  await expect(first.getByRole("alert")).toContainText("Another window changed the draft");
  expect(readFileSync(file, "utf8")).toBe("saved");
  await first.getByRole("button", { name: "Use the disk's version" }).click();
  await expect(first.locator(".cm-content")).toHaveText("saved");
  expect(await read()).toEqual(newer);
  await added.click();
  await expect(editor).toHaveText("previous draft from tab two");
  await second.getByRole("button", { name: "Keep mine" }).click();
  await expect(second.getByText("Saved", { exact: true })).toBeVisible();
  expect(readFileSync(file, "utf8")).toBe("previous draft from tab two");
  expect(await read()).toBeNull();
  await original.click();
  await expect(first.locator(".cm-content")).toHaveText("previous draft from tab two");
  expect(await app.quit()).toBe(0);
});

test("choosing disk in one editor keeps the newer draft made by another editor", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder);
  execFileSync("git", ["init", "-q"], { cwd: folder });
  writeFileSync(join(folder, "notes.txt"), "saved\n");
  seedIndex(home, [
    { id: "edit", cwd: folder, title: "Changes", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const args = { id: "edit", path: "notes.txt" };
  const initial = await launch(home, {}, { inheritEnv: false });
  const revision = await invoke(initial.page, "save_editor_draft", { ...args, expected: null, text: "previous draft" });
  expect(await initial.quit()).toBe(0);
  const next = await openNotes(launch, home);
  await expect(next.editor).toContainText("previous draft");
  const other = await invoke(next.page, "save_editor_draft", { ...args, expected: revision, text: "other draft" });
  await next.files.getByRole("button", { name: "Use the disk's version" }).click();
  await expect(next.editor).toHaveText("saved");
  await expect(next.files.getByRole("alert")).toHaveCount(0);
  expect(await invoke(next.page, "read_editor_draft", args)).toEqual({ revision: other, text: "other draft" });
  await next.page.keyboard.press("ControlOrMeta+q");
  await expectQuit(next, () => next.page.keyboard.press("ControlOrMeta+q"));
  const last = await openNotes(launch, home);
  await expect(last.editor).toContainText("other draft");
  expect(await last.quit()).toBe(0);
});

test("an edit given up for the disk's version stays given up when the disk changes in the same moment", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "work");
  const path = join(folder, "notes.txt");
  mkdirSync(folder);
  execFileSync("git", ["init", "-q"], { cwd: folder });
  writeFileSync(path, "initial\n");
  seedIndex(home, [
    { id: "edit", cwd: folder, title: "Changes", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const first = await openNotes(launch, home);
  await first.editor.click();
  await first.page.keyboard.press("ControlOrMeta+End");
  await first.page.keyboard.insertText("given up");
  writeFileSync(path, "external\n");
  await expect(first.files.getByRole("alert")).toContainText("changed on disk");
  // While the copy of the edit is being removed, the window reads the file again, as after another change on disk.
  await first.page.evaluate(() => {
    const real = window.fetch;
    window.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input instanceof Request ? input.url : input);
      const body = typeof init?.body === "string" ? init.body : new TextDecoder().decode(init?.body as ArrayBuffer);
      if (url.endsWith("/save_editor_draft") && (JSON.parse(body) as { text: string | null }).text === null) {
        window.dispatchEvent(new Event("focus"));
        await new Promise((resolve) => setTimeout(resolve, 500));
        document.body.dataset.testRemoved = "";
      }
      return real(input, init);
    }) as typeof fetch;
  });
  await first.files.getByRole("button", { name: "Use the disk's version" }).click();
  await expect(first.editor).toHaveText("external");
  await expect(first.page.locator("body")).toHaveAttribute("data-test-removed", "");
  expect(await first.quit()).toBe(0);
  const last = await openNotes(launch, home);
  await expect(last.editor).toHaveText("external");
  await expect(last.files.getByRole("alert")).toHaveCount(0);
  expect(await last.quit()).toBe(0);
});

test("a deleted file with an unsaved draft remains reachable after restart until it is restored or discarded", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "work");
  const path = join(folder, "notes.txt");
  mkdirSync(folder);
  execFileSync("git", ["init", "-q"], { cwd: folder });
  writeFileSync(path, "initial\r\n");
  seedIndex(home, [
    { id: "edit", cwd: folder, title: "Changes", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);

  const first = await openNotes(launch, home);
  await first.editor.click();
  await first.page.keyboard.press("ControlOrMeta+End");
  await first.page.keyboard.insertText("uncommitted");
  unlinkSync(path);
  await expect(first.files.getByRole("alert")).toContainText("deleted on disk");
  expect(await first.quit()).toBe(0);
  expect(existsSync(path)).toBe(false);

  const next = await openNotes(launch, home);
  await expect(next.editor).toContainText("uncommitted");
  await expect(next.files.getByRole("alert")).toContainText("deleted on disk");
  const shown = next.files.locator("[data-editor]");
  await shown.evaluate((element: HTMLElement) => (element.dataset.first = ""));
  await next.files.getByRole("button", { name: "Restore my version" }).click();
  await expect(next.files.getByText("Saved", { exact: true })).toBeVisible();
  expect(readFileSync(path, "utf8")).toBe("initial\r\nuncommitted");

  await next.editor.click();
  await next.page.keyboard.press("ControlOrMeta+End");
  await next.page.keyboard.insertText(" to discard");
  writeFileSync(path, "external\n");
  await expect(next.files.getByRole("alert")).toContainText("changed on disk");
  await expect(shown, "the editor stayed through the restore").toHaveAttribute("data-first");
  await next.files.getByRole("button", { name: "Use the disk's version" }).click();
  await expect(next.editor).toHaveText("external");
  expect(await next.quit()).toBe(0);
  const last = await openNotes(launch, home);
  await expect(last.editor).toHaveText("external");
  await expect(last.files.getByRole("alert")).toHaveCount(0);
  expect(await last.quit()).toBe(0);
});

test("the editor recovers an unresolved edit after process loss and keeps both versions until a choice", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "work");
  const path = join(folder, "notes.txt");
  mkdirSync(folder);
  execFileSync("git", ["init", "-q"], { cwd: folder });
  writeFileSync(path, "initial\n");
  seedIndex(home, [
    { id: "edit", cwd: folder, title: "Changes", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);

  const first = await openNotes(launch, home);
  await first.editor.click();
  await first.page.keyboard.press("ControlOrMeta+End");
  await first.page.keyboard.insertText("unsaved edit");
  writeFileSync(path, "external edit\n");
  await expect(first.files.getByRole("alert")).toBeVisible();
  await expect(first.editor).toContainText("unsaved edit");
  const stopped = once(first.process, "exit");
  first.process.kill("SIGKILL");
  await stopped;
  expect(readFileSync(path, "utf8")).toBe("external edit\n");

  const next = await openNotes(launch, home);
  await expect(next.editor).toContainText("unsaved edit");
  await expect(next.files.getByRole("alert")).toContainText(/recover/i);
  expect(readFileSync(path, "utf8")).toBe("external edit\n");
  await next.files.getByRole("button", { name: "Keep mine" }).click();
  await expect(next.files.getByText("Saved", { exact: true })).toBeVisible();
  expect(readFileSync(path, "utf8")).toBe("initial\nunsaved edit");
  expect(await next.quit()).toBe(0);

  const last = await openNotes(launch, home);
  await expect(last.editor).toContainText("unsaved edit");
  await expect(last.files.getByRole("alert")).toHaveCount(0);
  expect(await last.quit()).toBe(0);
});

for (const version of readdirSync(fixtures)) {
  test(`a ${version} store survives compaction, interrupted writes, and restoring a backup alongside CLI data`, async ({
    launch,
  }) => {
    const home = newHome();
    const profile = join(home, ".agents");
    const root = join(profile, "app");
    cpSync(join(fixtures, version), root, { recursive: true });
    const project = join(home, "project");
    const worktree = join(home, "worktree");
    mkdirSync(project);
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.invalid", ...args], {
        cwd: project,
        env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
      });
    git("init", "-q");
    git("commit", "-qm", "Initial", "--allow-empty");
    git("worktree", "add", "-q", "--detach", worktree);

    const cliId = "abc12345";
    const cli =
      [
        { type: "session", id: cliId, cwd: worktree, model: "test", timestamp: 1 },
        { type: "title", title: "CLI sample" },
        { type: "future", nested: { retained: true } },
      ]
        .map((line) => JSON.stringify(line))
        .join("\n") + "\n";
    const attachment = join(root, "blobs", "sample.txt");
    const kept = new Map([
      [join(profile, "sessions", `${cliId}.jsonl`), cli],
      [join(profile, "settings.json"), '{"model":"test","future":{"custom":true}}'],
      [join(root, "keybindings.json"), '{"ade::ToggleSidebar":"secondary-shift-u"}'],
      [join(root, "settings.json"), '{"enter_sends":false,"future":{"custom":true}}'],
      [join(root, "terminals", "fixture.log"), "previous terminal\r\n"],
      [attachment, "attachment before migration\n"],
      [join(worktree, "uncommitted.txt"), "unsaved by Git\n"],
    ]);
    for (const [file, text] of kept) {
      mkdirSync(join(file, ".."), { recursive: true });
      writeFileSync(file, text);
    }

    const original = readIndex(home);
    const record = {
      ...original.find((row) => row.id === "fixture"),
      id: "fixture",
      cwd: worktree,
      project,
      command: [process.env.ADE_APP!, "--fake-agent"],
      draft: "draft before migration",
      draft_attachments: [attachment],
      worktree_setup: ["Setup complete"],
      stash: ["saved for later"],
      future: { info: ["a", "b"] },
    };
    const projectEntry = {
      ...original.find((row) => row.kind === "project"),
      path: project,
      settings: { enter_sends: true },
      extra: { kept: true },
    };
    const future = { kind: "newer", id: "fixture", payload: { retained: [true] } };
    seedIndex(home, [projectEntry, record, future]);
    const history = readSession(home, "fixture");
    history[0]!.event = { type: "user", text: "original prompt", attachments: [attachment] };
    seedSession(home, "fixture", history);
    const index = join(root, "index.log");
    const transcript = join(root, "sessions", "fixture.log");
    const bytes = readFileSync(transcript);
    const first = await launch(home, {}, { inheritEnv: false });
    await expect(first.page.getByTestId("chat")).toHaveAttribute("data-thread", "fixture");
    const args = { id: "fixture" };
    const opened = await invoke(first.page, "session_records", args);
    expect(opened).toMatchObject({ draft: record.draft, enter_sends: true, records: history });
    for (let i = 0; i < 16; i++) await invoke(first.page, "rename_session", { ...args, title: `updated ${i}` });
    expect(await first.quit()).toBe(0);

    const brokenTail = Buffer.from([8, 0, 0, 0]);
    appendFileSync(index, brokenTail);
    const torn = readFileSync(index);
    const second = await launch(home, {}, { inheritEnv: false });
    await expect(second.page.getByTestId("chat")).toHaveAttribute("data-thread", "fixture");
    expect(await invoke(second.page, "session_records", args)).toMatchObject({ draft: record.draft, records: history });
    expect(await second.quit()).toBe(0);
    expect(readFileSync(index + ".corrupt")).toEqual(torn);
    // Restore the exact bytes from the recovery copy and verify another launch preserves the older backup.
    cpSync(index + ".corrupt", index);
    const third = await launch(home, {}, { inheritEnv: false });
    await expect(third.page.getByTestId("chat")).toHaveAttribute("data-thread", "fixture");
    await third.page.keyboard.press("ControlOrMeta+Shift+u");
    await expect(third.page.getByRole("complementary", { name: "Sessions" })).toHaveCount(0);
    expect(await third.quit()).toBe(0);
    expect(readFileSync(index + ".corrupt")).toEqual(torn);
    expect(readFileSync(index + ".corrupt.1")).toEqual(torn);
    const saved = readIndex(home);
    expect(saved).toContainEqual(future);
    expect(saved.findLast((row) => row.kind === "project")).toMatchObject(projectEntry);
    expect(saved.findLast((row) => row.id === "fixture" && !row.kind)).toMatchObject({
      cwd: worktree,
      project,
      title: "updated 15",
      draft: record.draft,
      draft_attachments: record.draft_attachments,
      worktree_setup: record.worktree_setup,
      stash: record.stash,
      future: record.future,
    });
    expect(readFileSync(transcript)).toEqual(bytes);
    for (const [file, text] of kept) expect(readFileSync(file, "utf8")).toBe(text);
    // Git writes forward slashes on Windows too.
    expect(git("worktree", "list", "--porcelain").toString()).toContain(worktree.replaceAll("\\", "/"));
  });

  test(`a ${version} store opens with its transcript and keeps device data`, async ({ launch }) => {
    const home = newHome();
    const root = join(home, ".agents", "app");
    cpSync(join(fixtures, version), root, { recursive: true });
    const records = readSession(home, "fixture");
    const preserved = {
      "settings.json": '{"hibernate_minutes":120}',
      "keybindings.json": '{"ade::ToggleSidebar":"secondary-shift-u"}',
      "terminals/kept.log": "scrollback\r\n",
    };
    mkdirSync(join(root, "terminals"), { recursive: true });
    for (const [file, text] of Object.entries(preserved)) writeFileSync(join(root, file), text);

    const app = await launch(home);
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "fixture");
    const opened = (await invoke(app.page, "session_records", { id: "fixture" })) as { records: unknown[] };
    expect(opened.records).toMatchObject(records);
    await app.page.keyboard.press("ControlOrMeta+Shift+u");
    await expect(app.page.getByRole("complementary", { name: "Sessions" })).toHaveCount(0);
    expect(await app.quit()).toBe(0);
    expect(readSession(home, "fixture")).toEqual(records);
    for (const [file, text] of Object.entries(preserved)) expect(readFileSync(join(root, file), "utf8")).toBe(text);
  });
}

test("OPS-16 recovery copies a safe explanation without changing an incompatible index", async ({ launch }) => {
  const home = newHome();
  const root = join(home, ".agents", "app");
  mkdirSync(root, { recursive: true });
  const index = join(root, "index.log");
  const original = Buffer.from("ADE\x03\x00\x00\x00private newer format");
  writeFileSync(index, original);
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByRole("heading", { name: /session index/ })).toBeVisible();
  await page.evaluate(() => {
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (text: string) => {
          document.body.dataset.copied = text;
        },
      },
    });
  });
  await page.getByRole("button", { name: "Copy details" }).click();
  await expect(page.getByRole("status")).toHaveText("Details copied.");
  const text = await page.locator("body").getAttribute("data-copied");
  expect(text).toContain("index.log");
  expect(text).not.toContain("private newer format");
  expect(text).not.toContain(home);
  await expect(invoke(page, "sessions", {})).rejects.toThrow();
  await app.quit();
  expect(readFileSync(index)).toEqual(original);
  expect(existsSync(index + ".corrupt")).toBe(false);
  expect(existsSync(join(root, "settings.json"))).toBe(false);
});
