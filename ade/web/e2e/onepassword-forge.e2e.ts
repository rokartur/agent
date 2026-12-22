import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("INT-09: removal clears only device 1Password links in host, Jira and Linear settings", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, []);
  const path = join(home, ".agents", "app", "forge.json");
  const reference = "op://Work/Agent/field";
  const before = {
    hosts: [{ host: "fixture.invalid", token: reference, api_token: "keychain:kept", future: true }],
    linear: [{ name: "Team", key: reference }],
    jira: [{ site: "fixture.invalid", token: reference }],
    writing_instructions: "Retain " + reference,
  };
  writeFileSync(path, JSON.stringify(before));
  const app = await launch(
    home,
    { PATH: "/usr/bin:/bin", SHELL: "/bin/sh", T3CODE_FEATURE_FLAGS: "secret_providers" },
    { inheritEnv: false },
  );
  try {
    await invoke(app.page, "secret_provider", { request: { action: "save", mode: "desktop" } });
    expect(JSON.parse(readFileSync(path, "utf8"))).toEqual(before);
    await invoke(app.page, "secret_provider", { request: { action: "remove" } });
    expect(JSON.parse(readFileSync(path, "utf8"))).toEqual({
      ...before,
      hosts: [{ ...before.hosts[0], token: "" }],
      linear: [{ name: "Team", key: "" }],
      jira: [{ site: "fixture.invalid", token: "" }],
    });
  } finally {
    await app.quit();
  }
});

test("INT-09: a competing device edit preserves the newer change and rolls back host links", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, []);
  const root = join(home, ".agents", "app");
  const path = join(root, "forge.json");
  const before = JSON.stringify({ hosts: [{ host: "fixture.invalid", token: "op://Work/Agent/field", future: true }] });
  writeFileSync(path, before);
  const app = await launch(
    home,
    { PATH: "/usr/bin:/bin", SHELL: "/bin/sh", T3CODE_FEATURE_FLAGS: "secret_providers" },
    { inheritEnv: false },
  );
  try {
    await invoke(app.page, "secret_provider", { request: { action: "save", mode: "desktop" } });
    const settings = join(root, "settings.json");
    const latest = JSON.parse(readFileSync(settings, "utf8"));
    latest.secretProviders.onepassword = "connect";
    writeFileSync(settings, JSON.stringify(latest));
    await expect(invoke(app.page, "secret_provider", { request: { action: "remove" } })).rejects.toThrow(
      /changed outside/,
    );
    expect(readFileSync(path, "utf8")).toEqual(before);
    expect(JSON.parse(readFileSync(settings, "utf8"))).toEqual(latest);
  } finally {
    await app.quit();
  }
});
