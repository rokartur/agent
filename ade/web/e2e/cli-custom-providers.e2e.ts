import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("SET-49: custom CLI providers reload from disk and expose no connection details", async ({ launch }) => {
  const home = newHome();
  const path = join(home, ".agents", "settings.json");
  mkdirSync(join(home, ".agents"), { recursive: true });
  const settings = {
    custom_providers: [
      { name: "groq" },
      { name: "openai" },
      {
        name: "local",
        base_url: "https://private-865.example.test/v1",
        api_key_env: "PRIVATE_FIXTURE_ENV",
        models: [{ id: "test" }],
      },
      {
        name: "lab",
        base_url: "http://127.0.0.1",
        api: "anthropic",
        models: [{ id: "test", max_tokens: 8000, context_window: 40000 }],
      },
      { name: "bad/name", base_url: "http://127.0.0.1" },
      { name: "anthropic", base_url: "http://127.0.0.1" },
    ],
  };
  writeFileSync(path, JSON.stringify(settings));
  seedIndex(home, [{ id: "s", title: "Test", cwd: home, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "s");
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Providers", exact: true })
    .click();
  const list = page.locator("#agent-custom-providers");
  await expect(list.getByRole("button", { name: "Edit CLI settings in system editor" })).toBeEnabled();
  await expect(list).toContainText("Some entries are invalid or hidden");
  await expect(list).not.toContainText("bad/name");
  await list.getByText("groq · Chat Completions", { exact: true }).click();
  await expect(list.getByText("The CLI requests the model list from the provider.").first()).toBeVisible();
  await expect(list.getByText("openai · Responses", { exact: true })).toBeVisible();
  await list.getByText("local · Chat Completions", { exact: true }).click();
  await expect(list.getByText("local/test", { exact: true })).toBeVisible();
  await expect(list).toContainText("Context 32768, output 16384");
  await list.getByText("lab · Messages", { exact: true }).click();
  await expect(list).toContainText("Context 40000, output 8000");
  expect(JSON.stringify(await invoke(page, "provider_routing", { change: null }))).not.toMatch(
    /PRIVATE_FIXTURE_ENV|private-865/,
  );
  writeFileSync(path, JSON.stringify({ custom_providers: [{ name: "meta" }] }));
  await list.getByRole("button", { name: "Reload providers" }).click();
  await expect(list.getByText("meta · Responses", { exact: true })).toBeVisible();
  await expect(list).not.toContainText("local/test");
  await app.quit();
});
