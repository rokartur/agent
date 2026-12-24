import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

for (const mode of ["respond", "missing", "disabled", "silent", "denied"]) {
  test("SET-50: local LSP after Write, " + mode, async ({ shared }) => {
    test.skip(process.platform === "win32" || /\s/.test(process.execPath), "POSIX executable path without spaces");
    if (mode === "silent") test.setTimeout(80000);
    const dir = join(shared.cwd, "orchard");
    mkdirSync(join(dir, "src"), { recursive: true });
    writeFileSync(join(dir, ".root"), "");
    const file = join(dir, "src", "list.fruit");
    writeFileSync(file, "Apple");
    copyFileSync("e2e/fixtures/serve-lsp.cjs", join(dir, "server.cjs"));
    const command =
      mode === "missing"
        ? "missing-lsp-fixture-872"
        : mode === "disabled"
          ? ""
          : mode === "denied"
            ? "./server.cjs"
            : process.execPath + " server.cjs " + mode;
    const path = join(shared.home, ".agents", "settings.json");
    writeFileSync(
      path,
      JSON.stringify({
        ...JSON.parse(readFileSync(path, "utf8")),
        lsp: { orchard: { command, extensions: ["fruit"], roots: [".root"] } },
      }),
    );
    const { page } = await openSource(shared, { trustProject: true });
    shared.model.replies.push(
      { tool: { name: "Write", id: "edit", input: { file_path: file, content: "Pear" } } },
      { text: "Edited." },
    );
    await submit(page, "Change the list.");
    await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
    await expect(replies(page).last()).toContainText("Edited.", { timeout: mode === "silent" ? 45000 : 10000 });
    expect(readFileSync(file, "utf8").trim()).toBe("Pear");
    const log = join(dir, "requests.log");
    const notes = chat(page).locator('[data-row="note"]').filter({ hasText: "* lsp:" });
    if (mode === "respond") {
      expect(readFileSync(log, "utf8")).toContain(
        "textDocument/didOpen\ntextDocument/diagnostic\ntextDocument/didChange\ntextDocument/diagnostic",
      );
      expect(shared.model.received("1:1 new-error-642")).toBe(true);
      for (const absent of ["preexisting-641", "warning-643"]) expect(shared.model.received(absent)).toBe(false);
    } else if (mode === "disabled") {
      expect(existsSync(log)).toBe(false);
      await expect(notes).toHaveCount(0);
    } else {
      await expect(notes).toContainText(
        mode === "missing" ? "is not installed" : mode === "denied" ? "cannot start" : "gave no answer",
      );
      await expect(notes).toContainText("no orchard diagnostics in this session");
    }
  });
}

test("TOOL-34: LSP queries show the server's answers and a file without a server is an error", async ({ shared }) => {
  test.skip(process.platform === "win32" || /\s/.test(process.execPath), "POSIX executable path without spaces");
  const file = "fruit list.fruit";
  writeFileSync(join(shared.cwd, file), "orchard\n    pear\n");
  writeFileSync(join(shared.cwd, "notes.unknown"), "orchard");
  copyFileSync("e2e/fixtures/serve-lsp.cjs", join(shared.cwd, "server.cjs"));
  const path = join(shared.home, ".agents", "settings.json");
  writeFileSync(
    path,
    JSON.stringify({
      ...JSON.parse(readFileSync(path, "utf8")),
      expand_tools: true,
      lsp: { orchard: { command: process.execPath + " server.cjs", extensions: ["fruit"], roots: [".git"] } },
    }),
  );
  const { page } = await openSource(shared, { trustProject: true });
  const at = { line: 2, character: 5 };
  const queries: [string, object, string][] = [
    ["goToDefinition", at, `${file}:2:5`],
    ["goToImplementation", at, `${file}:7:1`],
    ["findReferences", at, `${file}:2:1\n${file}:5:1`],
    ["hover", at, "pear: Fruit 512\n\nSweet and green."],
    ["documentSymbol", {}, "Orchard (line 1)\n  Pear (line 2)"],
    ["workspaceSymbol", { query: "Pear" }, `PearTree (${file}:3)`],
    ["documentSymbol", { filePath: "notes.unknown" }, "No LSP server configured for .unknown files."],
  ];
  shared.model.replies.push(
    ...queries.map(([operation, more], ix) => ({
      tool: { id: "query-" + ix, name: "LSP", input: { operation, filePath: file, ...more } },
    })),
    { text: "Looked around." },
  );
  await submit(page, "Look around the orchard.");
  await expect(replies(page).last()).toContainText("Looked around.");
  const results = shared.model.requests
    .at(-1)!
    .messages.flatMap((message) => (Array.isArray(message.content) ? message.content : []))
    .filter((block) => block.type === "tool_result");
  expect(results.map((block) => [String(block.content), block.is_error === true])).toEqual(
    queries.map(([, , answer], ix) => [answer, ix === 6]),
  );
  const answers = chat(page).locator('[data-row="tools"] pre');
  for (const [, , answer] of queries) await expect(answers.filter({ hasText: answer }).first()).toBeVisible();
  await expect(
    chat(page).locator('[data-row="tools"] button.text-danger').filter({ hasText: "notes.unknown" }),
  ).toHaveCount(2);
  await capture(page, "lsp-queries");
});

test("DOC-04: repair a language error and a failing edit hook in the original turn", async ({ shared }) => {
  test.skip(process.platform === "win32" || /\s/.test(process.execPath), "POSIX hook and LSP executable");
  const file = join(shared.cwd, "list.fruit");
  writeFileSync(file, "Apple");
  copyFileSync("e2e/fixtures/serve-lsp.cjs", join(shared.cwd, "server.cjs"));
  const path = join(shared.home, ".agents", "settings.json");
  writeFileSync(
    path,
    JSON.stringify({
      ...JSON.parse(readFileSync(path, "utf8")),
      lsp: { orchard: { command: process.execPath + " server.cjs respond", extensions: ["fruit"], roots: [".git"] } },
    }),
  );
  const { page, server } = await openSource(shared, { trustProject: true });
  mkdirSync(join(shared.cwd, ".agents"), { recursive: true });
  const hook = "cat list.fruit >> checked.log; grep -q Plum list.fruit || { echo missing-plum-644 >&2; exit 1; }";
  writeFileSync(join(shared.cwd, ".agents", "edit-hooks.json"), JSON.stringify({ onStop: { "*.fruit": hook } }));
  const write = (id: string, content: string) => ({ tool: { name: "Write", id, input: { file_path: file, content } } });
  shared.model.replies.push(
    write("first", "Pear\n"),
    write("second", "Apple\n"),
    { text: "Check the list." },
    write("third", "Plum\n"),
    { text: "List corrected." },
  );
  await submit(page, "Update the list and address diagnostics.");
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await allow.click();
  await expect.poll(() => shared.model.received("1:1 new-error-642")).toBe(true);
  await allow.click();
  await expect.poll(() => readFileSync(file, "utf8").trim()).toBe("Apple");
  await allow.click();
  await expect.poll(() => shared.model.received("missing-plum-644")).toBe(true);
  await allow.click();
  await expect.poll(() => readFileSync(file, "utf8").trim()).toBe("Plum");
  await allow.click();
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  expect(readFileSync(join(shared.cwd, "checked.log"), "utf8").trim().split(/\s+/)).toEqual(["Apple", "Plum"]);
  expect(shared.model.received("preexisting-641")).toBe(false);
  expect(shared.model.received("warning-643")).toBe(false);
  expect(shared.model.requests).toHaveLength(6);
  await expect(replies(page).last()).toContainText("List corrected.");
});
