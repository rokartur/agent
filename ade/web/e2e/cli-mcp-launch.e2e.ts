import { mkdirSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("CMD-38: MCP settings apply to each subsequent ACP session/new", async ({ launch }) => {
  const home = newHome();
  const logs = join(home, ".fixture");
  mkdirSync(logs);
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(
    home,
    ["first", "second", "third"].map((id, i) => ({ id, title: id, updated: 3 - i, cwd: home, command })),
  );
  const app = await launch(home, { ADE_FAKE_DUMP: logs, ADE_ORCHARD: "fixture-orchard" }, { inheritEnv: false });
  const page = app.page;
  const chat = page.getByTestId("chat");
  const calls = () =>
    readdirSync(logs)
      .filter((name) => name.endsWith(".json"))
      .map((name) => JSON.parse(readFileSync(join(logs, name), "utf8")))
      .filter((row) => row.method === "session/new");
  const received = () =>
    calls().filter((row) => row.params.mcpServers.some((server: { name: string }) => server.name === "orchard"));
  await expect(chat).toHaveAttribute("data-thread", "first");
  await expect.poll(() => calls().length).toBe(1);
  expect(received()).toHaveLength(0);
  for (const name of ["t3-code", "T3-Code-Direct"]) {
    await expect(
      invoke(page, "add_mcp_server", { project: null, name, target: "node" }).catch(String),
    ).resolves.toContain("reserved");
  }
  await invoke(page, "add_mcp_server", { project: null, name: "missing", target: "node ${ADE_UNSET_MCP_REQUIRED}" });
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("tab", { name: "This device" }).click();
  await settings.getByRole("button", { name: "MCP servers", exact: true }).click();
  await settings.getByLabel("Name", { exact: true }).fill("orchard");
  await settings
    .getByLabel("Command and arguments, or an http URL")
    .fill("${env:ADE_ORCHARD} --${ADE_UNSET_MCP_OPTION:-local} ${ADE_ORCHARD}");
  await settings.getByRole("button", { name: "Add server" }).click();
  await expect(settings.getByRole("listitem", { name: "orchard" })).toContainText(
    "${env:ADE_ORCHARD} --${ADE_UNSET_MCP_OPTION:-local} ${ADE_ORCHARD}",
  );
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  for (const [index, id] of ["second", "third"].entries()) {
    await page.locator('[data-session="' + id + '"]').click();
    await expect(chat).toHaveAttribute("data-thread", id);
    await expect.poll(() => received().length).toBe(index + 1);
  }
  expect(calls()).toHaveLength(3);
  for (const call of received()) {
    expect(call.params.mcpServers).not.toContainEqual(expect.objectContaining({ name: "missing" }));
    expect(call.params.mcpServers).toContainEqual({
      name: "orchard",
      command: "fixture-orchard",
      args: ["--local", "fixture-orchard"],
      env: [],
    });
  }
  await app.quit();
});
