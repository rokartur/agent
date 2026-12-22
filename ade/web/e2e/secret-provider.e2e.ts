import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "Uses a POSIX op fixture.");
const ref = "op://Work/Agent/field";
test("INT-08: the feature is opt-in and disabled reads never run a command", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, []);
  const app = await launch(home, { PATH: "/usr/bin:/bin", SHELL: "/bin/sh" }, { inheritEnv: false });
  try {
    expect(await invoke(app.page, "secret_provider", { request: { action: "read" } })).toMatchObject({
      enabled: false,
    });
    await expect(invoke(app.page, "secret_provider", { request: { action: "check", reference: ref } })).rejects.toThrow(
      /unavailable/,
    );
  } finally {
    await app.quit();
  }
});
test("INT-08/09: isolate op modes, verify a reference, use it at runtime, then clear it", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, []);
  const bin = join(home, "bin"),
    history = join(home, "history"),
    file = join(home, ".agents", "app", "settings.json");
  mkdirSync(bin, { recursive: true });
  writeFileSync(
    join(bin, "op"),
    `#!/bin/sh
[ "$#" = "4" ] && [ "$1" = read ] && [ "$2" = --no-newline ] && [ "$3" = -- ] || exit 3
case "$4" in
 op://Work/Agent/locked) echo "diagnostic-never-forwarded" >&2; exit 1;;
 op://Work/Agent/field) ;;
 *) exit 2;;
esac
case "$OP_SERVICE_ACCOUNT_TOKEN:$OP_CONNECT_HOST:$OP_CONNECT_TOKEN" in
 "::") mode=desktop;;
 "example-service::") mode=service;;
 ":https://fixture.invalid:example-connect") mode=connect;;
 *) exit 6;;
esac
echo "$mode" >> "$HOME/history"
printf "fixture-only-field"
`,
    { mode: 0o700 },
  );
  let received = false;
  const server = createServer((req, res) => {
    received = req.headers.authorization === "Bearer fixture-only-field";
    res.writeHead(received ? 200 : 401, { "content-type": "application/json" });
    res.end(JSON.stringify({ choices: [{ message: { content: "Local response" } }] }));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing address");
    const app = await launch(
      home,
      {
        PATH: bin + ":/usr/bin:/bin",
        SHELL: "/bin/sh",
        T3CODE_FEATURE_FLAGS: "secret_providers",
        OP_SERVICE_ACCOUNT_TOKEN: "example-service",
        OP_CONNECT_HOST: "https://fixture.invalid",
        OP_CONNECT_TOKEN: "example-connect",
      },
      { inheritEnv: false },
    );
    const { page } = app;
    try {
      await page.keyboard.press("ControlOrMeta+Comma");
      const nav = page.getByRole("navigation", { name: "Settings pages" });
      const secrets = nav.getByRole("button", { name: "Secrets", exact: true });
      await secrets.click();
      await page.getByRole("button", { name: "Add 1Password", exact: true }).click();
      const input = page.getByLabel("1Password reference", { exact: true });
      await input.fill("op://Work/Agent/locked");
      const check = page.getByRole("button", { name: "Check reference", exact: true });
      await check.click();
      await expect(page.getByRole("button", { name: "Open 1Password to unlock" })).toBeVisible();
      expect(await page.content()).not.toContain("diagnostic-never-forwarded");
      for (const [mode, label] of [
        ["desktop", "1Password CLI"],
        ["service", "Service Account"],
        ["connect", "1Password Connect"],
      ] as const) {
        if (mode !== "desktop") {
          await page.getByRole("radio", { name: new RegExp(label) }).check();
          await page.getByRole("button", { name: "Save connection" }).click();
          await expect(page.getByText("Active connection · " + label)).toBeVisible();
        }
        await input.fill(ref);
        await check.click();
        await expect(page.getByText("Reference verified")).toBeVisible();
        expect(readFileSync(history, "utf8").trim().split("\n").at(-1)).toBe(mode);
      }
      await nav.getByRole("button", { name: "Providers", exact: true }).click();
      await page.getByText("Text generators", { exact: true }).click();
      await page.getByRole("button", { name: "Add generator", exact: true }).click();
      await page.getByLabel("Generator type", { exact: true }).first().click();
      await page.getByRole("option", { name: "Custom", exact: true }).click();
      await page
        .getByLabel("OpenAI-compatible base URL", { exact: true })
        .fill("http://127.0.0.1:" + address.port + "/v1");
      await page.getByLabel("Generator model ID", { exact: true }).fill("local");
      const key = page.getByLabel("API key or secret reference", { exact: true });
      await key.fill("unsaved-test");
      const generators = page.locator("details").filter({ has: page.getByText("Text generators", { exact: true }) });
      await generators.getByRole("button", { name: "Use 1Password", exact: true }).click();
      await expect(key).toHaveValue("op://");
      await generators.getByRole("button", { name: "Use value", exact: true }).click();
      await expect(key).toHaveValue("");
      await generators.getByRole("button", { name: "Use 1Password", exact: true }).click();
      await key.fill(ref);
      await check.click();
      await expect(page.getByText("Reference verified")).toBeVisible();
      await page.getByRole("button", { name: "Save generator", exact: true }).click();
      const entry = page.getByRole("region", { name: "Custom local" });
      await entry.getByRole("button", { name: "Test", exact: true }).click();
      await expect(entry.getByText("Generator responded.")).toBeVisible();
      expect(received).toBe(true);
      expect(readFileSync(file, "utf8")).toContain(ref);
      for (const value of ["fixture-only-field", "example-connect", "example-service", "unsaved-test"]) {
        expect(readFileSync(file, "utf8")).not.toContain(value);
        expect(await page.content()).not.toContain(value);
      }
      await secrets.click();
      await page.getByRole("button", { name: "Remove 1Password" }).click();
      await page.getByRole("button", { name: "Remove and clear references" }).click();
      await expect(page.getByRole("button", { name: "Add 1Password", exact: true })).toBeVisible();
      expect(readFileSync(file, "utf8")).not.toContain(ref);
      expect(JSON.parse(readFileSync(file, "utf8")).textGenerators.items[0].model).toBe("local");
      await expect(invoke(page, "secret_provider", { request: { action: "check", reference: ref } })).rejects.toThrow(
        /Choose/,
      );
      expect(readFileSync(history, "utf8")).toBe("desktop\nservice\nconnect\nconnect\nconnect\n");
    } finally {
      await app.quit();
    }
  } finally {
    server.close();
  }
});

test("INT-08: a stalled 1Password read is stopped after 45 seconds", async ({ launch }) => {
  test.setTimeout(75_000);
  const home = newHome();
  seedIndex(home, []);
  const bin = join(home, "bin");
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, "op"), "#!/bin/sh\nexec /bin/sleep 120\n", { mode: 0o700 });
  const app = await launch(
    home,
    { PATH: bin + ":/usr/bin:/bin", SHELL: "/bin/sh", T3CODE_FEATURE_FLAGS: "secret_providers" },
    { inheritEnv: false },
  );
  try {
    await invoke(app.page, "secret_provider", { request: { action: "save", mode: "desktop" } });
    const started = Date.now();
    await expect(invoke(app.page, "secret_provider", { request: { action: "check", reference: ref } })).rejects.toThrow(
      /45 seconds/,
    );
    expect(Date.now() - started).toBeGreaterThanOrEqual(44_000);
    expect(Date.now() - started).toBeLessThan(56_000);
  } finally {
    await app.quit();
  }
});
