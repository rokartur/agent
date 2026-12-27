// The session is a real CLI on a synthetic test socket. A local pipe takes
// the place of the network so the test cannot contact a remote computer.
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, realpathSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, seedIndex } from "./app";
import { EDITOR } from "./editor";
import { test, type Shared } from "./serve-fixture";

async function workspace(shared: Shared, extraFile?: string) {
  test.skip(process.platform === "win32", "The test-only relay requires /bin/sh.");
  const { home, env, cwd } = shared;
  const local = join(home, "local");
  const remote = realpathSync(cwd);
  const marker = "Synthetic remote notes";
  const larger = "Search this remote line.\n".repeat(12_000);
  mkdirSync(local);
  writeFileSync(join(local, "local-only.txt"), "Local sample");
  writeFileSync(join(local, "notes.txt"), "Local copy");
  writeFileSync(join(remote, "notes.txt"), marker);
  writeFileSync(join(remote, "large.txt"), larger);
  writeFileSync(join(remote, "binary.bin"), new Uint8Array([0, 5, 0, 9]));
  writeFileSync(join(remote, ".gitignore"), "ignored.md\n");
  writeFileSync(join(remote, "ignored.md"), "Excluded");
  if (extraFile) writeFileSync(join(remote, extraFile), "Remote only");
  shared.startCLI({ trustProject: true });
  const server = await shared.attach();
  const id = "remote-view";
  const host = "studio-example";
  const script = join(home, "test-relay");
  writeFileSync(
    script,
    `#!/bin/sh
[ "$1" = connect ] && [ "$2" = --on ] && [ "$3" = studio-example ] || exit 64
exec "$HOME/socket" "$HOME/.agents/serve/${server.pid}.sock"
`,
  );
  chmodSync(script, 0o700);
  seedIndex(home, [
    {
      id,
      title: "Remote test",
      project: local,
      cwd: local,
      remote_cwd: remote,
      updated: 1,
      agent_session: server.session,
      command: [script, "serve", "--on", host],
    },
  ]);
  writeFileSync(
    join(home, ".agents", "app", "environments.json"),
    JSON.stringify({ hosts: { [host]: { route: { kind: "ssh", target: "test-user@studio-example" } } } }),
  );
  const editors = join(home, "test-editors");
  mkdirSync(editors);
  env.ADE_FAKE_EDITORS = editors;
  for (const command of ["code", "cursor", "zed", "idea", "file-manager", "trae"]) {
    const fake = join(editors, command);
    writeFileSync(fake, '#!/bin/sh\nprintf "%s\\n" "$@" >> "$HOME/links.log"\n');
    chmodSync(fake, 0o700);
  }
  const app = await shared.open();
  const change = (mode: "grant" | "revoke") =>
    execFileSync(
      join(home, "bin", "agent"),
      ["connect", "--workspace-write", mode, "--session", server.session, "--server", String(server.pid)],
      { cwd: remote, env: shared.env, timeout: 10_000, stdio: "pipe" },
    );
  return { app, server, marker, host, id, home, remote, local, change, larger };
}

test("FILE-13: remote Open in hands each editor one encoded SSH URI and refuses local launchers", async ({
  shared,
}) => {
  const name = "remote #λ & notes.txt";
  const { app, id, home, remote } = await workspace(shared, name);
  const { page } = app;
  await page.locator('[data-tab="files"]').click();
  const files = page.getByTestId("files");
  await files.getByRole("treeitem").filter({ hasText: name }).click();
  await expect(files.getByRole("document")).toHaveText(/Remote only/);
  const path = remote + "/" + name;
  const encoded = path.split("/").map(encodeURIComponent).join("/");
  const form = new URLSearchParams({ projectHint: path, u: "test-user" });
  const targets = [
    ["VS Code", "vscode://vscode-remote/ssh-remote+test-user%40studio-example" + encoded + ":1:1"],
    ["Cursor", "cursor://vscode-remote/ssh-remote+test-user%40studio-example" + encoded + ":1:1"],
    ["Zed", "zed://ssh/test-user@studio-example" + encoded],
    ["IntelliJ IDEA", "jetbrains://gateway/ssh/environment?h=studio-example&launchIde=true&ideHint=IU&" + form],
  ] as const;
  const opened: string[] = [];
  const log = join(home, "links.log");
  const links = () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : []);
  for (const [label, expected] of targets) {
    await files.getByRole("button", { name: "Choose editor" }).click();
    await expect(page.getByRole("menuitem", { name: /Finder|File Explorer|^Files$|Trae/ })).toHaveCount(0);
    await page.getByRole("menuitem", { name: label, exact: true }).click();
    opened.push(expected);
    await expect.poll(links).toEqual(opened);
  }
  for (const editor of ["file-manager", "trae"]) {
    await expect(invoke(page, "open_in_editor", { id, target: { editor, path: name, reveal: false } })).rejects.toThrow(
      /unsupported-editor/,
    );
  }
  expect(links()).toEqual(opened);
  expect(await app.quit()).toBe(0);
});

test("a remote workspace is read-only, scoped to the connected host and never resolved as a local path", async ({
  shared,
}) => {
  const { app, server, marker, host, id, home, remote, local } = await workspace(shared);
  const { page } = app;
  const args = { id, path: "notes.txt" };
  await expect(invoke(page, "read_text_file", args)).rejects.toThrow(/remote-workspace/);
  await expect(invoke(page, "preview_stat", args)).rejects.toThrow(/remote-workspace/);
  await expect(invoke(page, "save_editor_draft", { ...args, expected: null, text: "new" })).rejects.toThrow(
    /remote-workspace/,
  );
  await expect(
    invoke(page, "write_text_file", { ...args, expected: "Local copy", text: "new", revision: null }),
  ).rejects.toThrow(/remote-workspace/);
  await expect(invoke(page, "remote_write", { ...args, revision: "0".repeat(64), text: "changed" })).rejects.toThrow(
    /filesystem:write/,
  );
  await page.locator('[data-tab="files"]').click();
  const files = page.getByTestId("files");
  await expect(files).toContainText(host);
  await expect(files).toContainText("Read-only");
  const item = (name: string) => files.getByRole("treeitem").filter({ hasText: name });
  await expect(item("notes.txt")).toBeVisible();
  await expect(item("local-only.txt")).toHaveCount(0);
  await expect(item("ignored.md")).toHaveCount(0);
  await item("notes.txt").click();
  await expect(files.getByRole("document")).toContainText(marker);
  await expect(files.locator('[contenteditable="true"]')).toHaveCount(0);
  await files.getByRole("button", { name: "Choose editor" }).click();
  await expect(page.getByRole("menuitem", { name: "Trae", exact: true })).toHaveCount(0);
  await expect(page.getByRole("menuitem", { name: "Finder", exact: true })).toHaveCount(0);
  await page.getByRole("menuitem", { name: "VS Code", exact: true }).click();
  const uri = () => (existsSync(join(home, "links.log")) ? readFileSync(join(home, "links.log"), "utf8").trim() : "");
  await expect
    .poll(uri)
    .toBe(
      "vscode://vscode-remote/ssh-remote+test-user%40studio-example" +
        remote.split("/").map(encodeURIComponent).join("/") +
        "/notes.txt:1:1",
    );
  await files.getByRole("button", { name: "Back to the files" }).click();
  await item("large.txt").click();
  await expect(files.getByRole("button", { name: "Load anyway" })).toBeVisible();
  await expect(files).not.toContainText("Search this remote line.");
  await files.getByRole("button", { name: "Load anyway" }).click();
  await expect(files.getByRole("document")).toContainText("Search this remote line.");
  expect(await files.locator("[data-row]").count()).toBeLessThan(200);
  await files.getByRole("button", { name: "Back to the files" }).click();
  await item("large.txt").click();
  await expect(files.getByRole("button", { name: "Load anyway" })).toBeVisible();
  for (const path of ["../local/notes.txt", "ignored.md", "binary.bin"]) {
    await expect(invoke(page, "remote_read", { id, path, allowLarge: true })).rejects.toThrow();
  }
  const chat = page.getByTestId("chat");
  await expect(chat).toBeVisible();
  shared.model.replies.push({ text: "[Outside](../local/notes.txt) and [Remote source](notes.txt#L1)" });
  server.observer.send({ prompt: [{ type: "text", text: "Show me the remote links" }] });
  await chat.getByRole("link", { name: "Outside", exact: true }).click();
  await expect(chat).toContainText("This file is outside the remote workspace.");
  await expect(page.getByRole("button", { name: "Choose file" })).toHaveCount(0);
  await chat.getByRole("link", { name: "Remote source", exact: true }).click();
  const linked = page.getByTestId("file");
  await expect(linked).toContainText("Read-only");
  await expect(linked.getByRole("document")).toContainText(marker);
  await expect(linked).not.toContainText("Local copy");
  // Opening a link hydrates its tree and its document concurrently. The CLI
  // allows one background job per client, including across sibling windows.
  const [tree, first, second] = await Promise.all([
    invoke(page, "remote_workspace", { id }),
    invoke(page, "remote_read", { ...args, allowLarge: false }),
    invoke(page, "remote_read", { id, path: "large.txt", allowLarge: false }),
  ]);
  expect(tree).toMatchObject({ cwd: remote, paths: expect.arrayContaining(["notes.txt", "large.txt"]) });
  expect(first).toMatchObject({ cwd: remote, path: "notes.txt", text: marker });
  expect(second).toMatchObject({ cwd: remote, path: "large.txt", large: true, text: null });
  expect(shared.model.received(marker)).toBe(false);
  expect(server.observer.lines.some((line) => JSON.stringify(line).includes(marker))).toBe(false);
  expect(readFileSync(join(local, "notes.txt"), "utf8")).toBe("Local copy");
  expect(readFileSync(join(remote, "notes.txt"), "utf8")).toBe(marker);
  expect(await app.quit()).toBe(0);
});

test("host-granted editing checks revisions, keeps a revoked draft in this window and never updates a local file", async ({
  shared,
}) => {
  const { app, server, marker, id, home, remote, local, change } = await workspace(shared);
  const { page } = app;

  const path = join(remote, "notes.txt");
  const read = () => readFileSync(path, "utf8");
  const args = { id, path: "notes.txt", allowLarge: false };
  await expect(invoke(page, "remote_read", args)).resolves.toMatchObject({ permissions: [], revision: null });
  change("grant");
  const granted = (await invoke(page, "remote_read", args)) as { permissions: string[]; revision: string };
  expect(granted.permissions).toContain("filesystem:write");
  expect(granted.revision).toMatch(/^[a-f0-9]{64}$/);
  await page.locator('[data-tab="files"]').click();
  const files = page.getByTestId("files");
  const item = files.getByRole("treeitem").filter({ hasText: "notes.txt" });
  await item.click();
  await expect(files).toContainText("Editing on host");
  const editor = files.locator(EDITOR);
  await expect(editor).toHaveText(marker);
  const append = async (text: string) => {
    await editor.click();
    await page.keyboard.press("ControlOrMeta+End");
    await page.keyboard.insertText(text);
  };
  await append(" · Ω");
  await expect.poll(read).toBe(marker + " · Ω");
  await expect(files.getByText("Saved", { exact: true })).toBeVisible();
  await expect(
    invoke(page, "remote_write", { id, path: "notes.txt", revision: granted.revision, text: "stale" }),
  ).rejects.toThrow(/changed on the host/);
  expect(read()).toBe(marker + " · Ω");
  await append(" · keep");
  writeFileSync(path, "A newer host copy");
  await expect(files.getByRole("alert")).toContainText("changed on the host");
  await expect(editor).toContainText(" · keep");
  expect(read()).toBe("A newer host copy");
  await files.getByRole("button", { name: "Use the host's version" }).click();
  await expect(editor).toHaveText("A newer host copy");
  change("revoke");
  const draft = "volatile remote draft";
  await append(" " + draft);
  await expect(files.getByRole("alert")).toContainText("filesystem:write");
  await expect(files).toContainText("Read-only");
  await files.getByRole("button", { name: "Back to the files" }).click();
  await item.click();
  await expect(files).toContainText("Read-only");
  await expect(files).not.toContainText(draft);
  await expect(files.getByRole("document")).toHaveCount(0);
  await files.getByRole("button", { name: "Show unsaved edit" }).click();
  await expect(files.getByRole("document")).toContainText(draft);
  await expect(files.locator('[contenteditable="true"]')).toHaveCount(0);
  await files.getByRole("button", { name: "Hide unsaved edit" }).click();
  await expect(files.getByRole("document")).toHaveCount(0);
  change("grant");
  await files.getByRole("button", { name: "Retry", exact: true }).click();
  await expect(editor).toHaveCount(0);
  await expect(files).not.toContainText(draft);
  await files.getByRole("button", { name: "Resume editing", exact: true }).click();
  await expect(files.getByRole("alert")).toContainText("Recovered an unsaved edit");
  await expect(editor).toContainText(draft);
  expect(read()).toBe("A newer host copy");
  await files.getByRole("button", { name: "Keep mine", exact: true }).click();
  await expect.poll(read).toBe("A newer host copy " + draft);
  await expect(files.getByText("Saved", { exact: true })).toBeVisible();
  change("revoke");
  expect(readFileSync(join(local, "notes.txt"), "utf8")).toBe("Local copy");
  expect(shared.model.received(draft)).toBe(false);
  expect(server.observer.lines.some((line) => JSON.stringify(line).includes(draft))).toBe(false);
  expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain(draft);
  expect(existsSync(join(home, ".agents", "app", "editor-drafts"))).toBe(false);
  expect(await app.quit()).toBe(0);
});

test("a detached large remote edit requests fresh consent before loading the host version for recovery", async ({
  shared,
}) => {
  const { app, remote, larger, change } = await workspace(shared);
  const { page } = app;
  const path = join(remote, "large.txt");
  const marker = "Draft kept after the grant expired";
  const files = page.getByTestId("files");
  const item = files.getByRole("treeitem").filter({ hasText: "large.txt" });
  const load = files.getByRole("button", { name: "Load anyway" });
  const editor = files.locator(EDITOR);
  change("grant");
  await page.locator('[data-tab="files"]').click();
  await item.click();
  await load.click();
  await expect(editor).toContainText("Search this remote line.");
  change("revoke");
  await editor.focus();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.insertText(marker + "\n");
  await expect(files.getByRole("alert")).toContainText("filesystem:write");
  await files.getByRole("button", { name: "Back to the files" }).click();
  change("grant");
  await item.click();
  await expect(files.getByRole("document")).toHaveCount(0);
  await files.getByRole("button", { name: "Show unsaved edit" }).click();
  await expect(files.getByRole("document")).toContainText(marker);
  await expect(editor).toHaveCount(0);
  await expect(load).toBeVisible();
  expect(readFileSync(path, "utf8")).toBe(larger);
  await load.click();
  await expect(files.getByRole("alert")).toContainText("Recovered an unsaved edit");
  await expect(editor).toContainText(marker);
  await files.getByRole("button", { name: "Keep mine", exact: true }).click();
  await expect.poll(() => readFileSync(path, "utf8") === marker + "\n" + larger).toBe(true);
  await expect(files.getByText("Saved", { exact: true })).toBeVisible();
  change("revoke");
  expect(await app.quit()).toBe(0);
});

test("quit lets the user privately recover a detached edit after the host file is gone", async ({ shared }) => {
  const { app, remote, change, home } = await workspace(shared);
  const { page } = app;
  const marker = "unsaved private remote example";
  const files = page.getByTestId("files");
  change("grant");
  await page.locator('[data-tab="files"]').click();
  await files.getByRole("treeitem").filter({ hasText: "notes.txt" }).click();
  const editor = files.locator(EDITOR);
  await expect(editor).toContainText("Synthetic remote notes");
  change("revoke");
  await editor.focus();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText(marker);
  await expect(files.getByRole("alert")).toContainText("filesystem:write");
  await files.getByRole("button", { name: "Back to the files" }).click();
  unlinkSync(join(remote, "notes.txt"));
  await page.keyboard.press("ControlOrMeta+q");
  await page.keyboard.press("ControlOrMeta+q");
  const blocked = page.getByRole("alert").filter({ hasText: "Agent stayed open" });
  await expect(blocked).toBeVisible();
  await expect(blocked).not.toContainText(marker);
  const review = blocked.getByRole("button", { name: "Review unsaved edits" });
  await expect(review).toBeVisible();
  await review.click();
  const modal = page.getByRole("dialog", { name: "Unsaved remote edits" });
  await expect(modal).not.toContainText(marker);
  await expect(modal.getByRole("textbox")).toHaveCount(0);
  await modal.getByRole("button", { name: "Show unsaved edit" }).click();
  const field = modal.getByRole("textbox", { name: "Unsaved remote edit 1" });
  await expect(field).toHaveValue(marker);
  await expect(field).not.toBeEditable();
  await page.keyboard.press("Escape");
  await expect(modal).not.toBeVisible();
  await review.click();
  await expect(modal.getByRole("textbox")).toHaveCount(0);
  await modal.getByRole("button", { name: "Show unsaved edit" }).click();
  await modal.getByRole("button", { name: "Discard unsaved edit", exact: true }).click();
  await modal.getByRole("button", { name: "Keep edit", exact: true }).click();
  await expect(field).toHaveValue(marker);
  await modal.getByRole("button", { name: "Discard unsaved edit", exact: true }).click();
  await modal.getByRole("button", { name: "Confirm discard", exact: true }).click();
  await expect(modal).not.toBeVisible();
  await expect(review).toHaveCount(0);
  expect(existsSync(join(remote, "notes.txt"))).toBe(false);
  expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain(marker);
  expect(existsSync(join(home, ".agents", "app", "editor-drafts"))).toBe(false);
  expect(await app.quit()).toBe(0);
});

test("WIN-45: a remote workspace offers its file tree but hides local repository actions", async ({ shared }) => {
  const { app, id } = await workspace(shared);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", id);
  await page.keyboard.press("ControlOrMeta+t");
  const item = (name: string) => page.getByRole("menuitem", { name, exact: true });
  await expect(item("Files")).toBeEnabled();
  for (const name of ["Diff", "Pull request", "Linked items", "Issues"]) await expect(item(name)).toHaveCount(0);
  await item("Files").click();
  await expect(page.getByTestId("files")).toContainText("notes.txt");
  await app.quit();
});

test("CHAT-32: a remote session refuses local folders without opening a chooser", async ({ shared }) => {
  shared.env.ADE_FAKE_PICKED_FOLDER = shared.home;
  const { app, id } = await workspace(shared);
  const thread = app.page.getByTestId("chat");
  await expect(thread).toHaveAttribute("data-thread", id);
  const field = thread.getByRole("textbox", { name: "Message" });
  await field.fill("Keep the remote draft");
  await thread.getByRole("button", { name: "Add files and more" }).click();
  await app.page.getByRole("menuitem", { name: "Folder…", exact: true }).click();
  await expect(thread.getByText(/Local folders cannot be attached/)).toBeVisible();
  await expect(field).toHaveValue("Keep the remote draft");
  await expect(thread.locator('[data-slot="attachment"]')).toHaveCount(0);
  await app.quit();
});
