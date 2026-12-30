import { execFileSync } from "node:child_process";
import { once } from "node:events";
import {
  appendFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import {
  expect,
  invoke,
  newHome,
  readIndex,
  readSession,
  seedDocked as seedIndex,
  seedSession,
  test,
  type Launch,
} from "./app";
import { onTestVolume } from "./migration-volume";

const fixtures = join(import.meta.dirname, "../../tests/fixtures/store");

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

async function openNotes(launch: Launch, home: string) {
  const app = await launch(home, {}, { inheritEnv: false });
  await app.page.locator('[data-tab="files"]').first().click();
  const files = app.page.getByTestId("files");
  await files.getByRole("treeitem", { name: /notes\.txt/ }).click();
  const editor = files.locator(".cm-content");
  await expect(editor).toBeVisible();
  return { ...app, files, editor };
}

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
  const kept = (await shown.getAttribute("data-editor"))!;
  await next.files.getByRole("button", { name: "Restore my version" }).click();
  await expect(next.files.getByText("Saved", { exact: true })).toBeVisible();
  expect(readFileSync(path, "utf8")).toBe("initial\r\nuncommitted");

  await next.editor.click();
  await next.page.keyboard.press("ControlOrMeta+End");
  await next.page.keyboard.insertText(" to discard");
  writeFileSync(path, "external\n");
  await expect(next.files.getByRole("alert")).toContainText("changed on disk");
  await expect(shown, "the editor stayed through the restore").toHaveAttribute("data-editor", kept);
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
}
