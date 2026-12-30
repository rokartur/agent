import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chat, dialog, input, openSource, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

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
