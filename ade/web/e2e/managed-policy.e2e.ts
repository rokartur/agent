// CFG-22 and CFG-23 in the built app: a managed policy names the organization at every lock and links its support page,
// a policy that does not read stops the start, and each hard limit is refused by the app itself, not by the page alone.
//
// A debug build reads the policy from ADE_POLICY_FILE. A release build ignores that variable, so on GitHub's runners,
// which are thrown away after the job, the policy goes to the system's own place: the file with sudo, on Windows the
// registry value a GPO sets, on macOS the managed preferences an MDM profile writes. A developer's computer never gets
// one.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type AddressInfo } from "node:net";
import { dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import type { ClientAccessView } from "../src/client-access-bindings";
import { expect, invoke, newHome, readSession, seedIndex, show, test } from "./app";

const RUNNER = process.env.GITHUB_ACTIONS === "true";
const WINDOWS = process.platform === "win32";
const MACOS = process.platform === "darwin";
/** A second source beside the file, which only a runner may write. Linux has none. */
const NATIVE = RUNNER && (WINDOWS || MACOS);
const SYSTEM = WINDOWS
  ? "C:\\ProgramData\\Agent\\policy.json"
  : MACOS
    ? "/Library/Application Support/Agent/policy.json"
    : "/etc/agent/policy.json";
const REGISTRY = "HKLM\\SOFTWARE\\Policies\\Rokartur\\Agent";
const PREFERENCES = "/Library/Managed Preferences/com.rokartur.agent.plist";
const HELP = "https://example.org/help";
const OWNER = `Orchard (${HELP})`;

/** Takes both sources off a runner, whichever of them a test installed. */
function uninstall() {
  if (!RUNNER) return;
  if (WINDOWS) {
    rmSync(SYSTEM, { force: true });
    // It fails when there is no such key.
    spawnSync("reg", ["delete", REGISTRY, "/f"]);
    expect(spawnSync("reg", ["query", REGISTRY]).status).not.toBe(0);
  } else execFileSync("sudo", ["rm", "-f", SYSTEM, ...(MACOS ? [PREFERENCES] : [])]);
}
test.afterEach(uninstall);

/** Installs `text` as the policy file and returns what a launch needs to read it. */
function policyFile(home: string, text: string): Record<string, string> {
  const own = join(home, "policy.json");
  writeFileSync(own, text);
  if (!RUNNER) return { ADE_POLICY_FILE: own };
  if (WINDOWS) {
    mkdirSync(dirname(SYSTEM), { recursive: true });
    writeFileSync(SYSTEM, text);
  } else {
    execFileSync("sudo", ["mkdir", "-p", dirname(SYSTEM)]);
    execFileSync("sudo", ["cp", own, SYSTEM]);
    execFileSync("sudo", ["chmod", "644", SYSTEM]);
  }
  return {};
}

/** The registry value a GPO sets, or the binary property list macOS keeps of an MDM profile. Only on a runner. */
function nativePolicy(home: string, text: string) {
  if (WINDOWS) {
    execFileSync("reg", ["add", REGISTRY, "/v", "Policy", "/t", "REG_SZ", "/d", text, "/f"]);
    return;
  }
  const own = join(home, "managed.plist");
  execFileSync("plutil", ["-create", "binary1", own]);
  execFileSync("plutil", ["-insert", "Policy", "-string", text, own]);
  execFileSync("sudo", ["mkdir", "-p", dirname(PREFERENCES)]);
  execFileSync("sudo", ["cp", own, PREFERENCES]);
  execFileSync("sudo", ["chmod", "644", PREFERENCES]);
}

const policy = (rest: Record<string, unknown>) =>
  JSON.stringify({ schemaVersion: 1, organization: "Orchard", supportUrl: HELP, ...rest });

/** Starts the app until it exits, as a refused start does, with what it wrote. */
function refusedStart(home: string, env: Record<string, string>, args = ["--remote-debugging-port=0"]) {
  return new Promise<{ code: number | null; errors: string }>((resolve, reject) => {
    const app = spawn(process.env.ADE_APP!, args, {
      env: { ...process.env, HOME: home, USERPROFILE: home, CFFIXED_USER_HOME: home, ADE_ONBOARDING: "off", ...env },
      stdio: ["ignore", "ignore", "pipe"],
    });
    let errors = "";
    const late = setTimeout(() => {
      app.kill("SIGKILL");
      reject(new Error(`The app started with a policy it cannot read. ${errors}`));
    }, 20_000);
    app.stderr.on("data", (chunk: Buffer) => (errors += chunk.toString()));
    app.once("error", reject);
    app.once("close", (code) => {
      clearTimeout(late);
      resolve({ code, errors });
    });
  });
}

/** Opens a page of Settings. */
async function settings(page: Page, section: string) {
  await show(page, `/settings/${section}`);
  return page.getByRole("region", { name: "Settings" });
}

test("a policy names the organization at each lock, and its support page opens in the browser", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, []);
  const tools = join(home, "tools");
  mkdirSync(tools);
  const text = policy({
    settings: {
      keep_awake: { value: false, locked: true },
      notifications: { value: { finished: false }, locked: true },
    },
  });
  let env: Record<string, string> = {};
  if (NATIVE) nativePolicy(home, text);
  else env = policyFile(home, text);
  const app = await launch(home, { ...env, ADE_MEDIA_TOOLS: tools });
  const { page } = app;
  expect(await invoke(page, "managed_policy")).toEqual({
    owner: "Orchard",
    support_url: HELP,
    channels: ["latest", "pre-release", "off"],
  });

  let shown = await settings(page, "background");
  const row = shown.locator("#keep-awake-while-agents-work");
  await expect(row).toContainText("Managed by Orchard.");
  await expect(row.getByRole("group", { name: "Keep awake while agents work" })).toHaveAttribute(
    "aria-disabled",
    "true",
  );
  // A row the policy leaves alone says nothing about it.
  await expect(shown.locator("#continue-threads-after-server-update")).not.toContainText("Managed by");
  await row.getByRole("link", { name: "Get help" }).click();
  await expect
    .poll(() => (existsSync(join(tools, "opened.log")) ? readFileSync(join(tools, "opened.log"), "utf8") : ""))
    .toBe(HELP + "\n");

  shown = await settings(page, "notifications");
  const field = shown.locator('[data-slot="settings-row"]').filter({ hasText: `Locked by ${OWNER}` });
  await expect(field.first().getByRole("link", { name: HELP })).toHaveAttribute("href", HELP);

  // The page is not what holds the lock: the command refuses too, and nothing is written.
  for (const path of [["keep_awake"], ["notifications", "finished"]])
    await expect(invoke(page, "set_setting", { project: null, path, value: true })).rejects.toThrow(/Orchard/);
  await app.quit();
  const file = join(home, ".agents", "app", "settings.json");
  expect(existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {}).not.toHaveProperty("keep_awake");
});

test("a policy that does not read, or comes from two places, stops the start and says why", async () => {
  test.setTimeout(180_000);
  const home = newHome();
  const bad: [string, RegExp][] = [
    ['{"schemaVersion":1,', /EOF|expected/],
    [policy({ limits: { maxRuntimeMod: "ask" } }), /unknown field `maxRuntimeMod`/],
    [
      policy({ settings: { keep_awke: { value: true, locked: true } } }),
      /Unknown or invalid policy setting: keep_awke/,
    ],
    [
      `{"schemaVersion":1,"organization":"Orchard","limits":{"clients":[],"clients":["desktop"]}}`,
      /duplicate policy key/,
    ],
    ['{"max_mode":"ask","max_mode":"full-access"}', /duplicate policy key/],
  ];
  for (const [text, reason] of bad) {
    const { code, errors } = await refusedStart(home, policyFile(home, text));
    expect(errors, text).toMatch(reason);
    expect(errors).toContain("policy.json");
    expect(code, text).toBe(1);
  }
  if (!RUNNER) {
    // A folder in place of the file, and a file without read access, are not "no policy".
    const folder = join(home, "folder.json");
    mkdirSync(folder);
    expect((await refusedStart(home, { ADE_POLICY_FILE: folder })).code).toBe(1);
    if (process.platform !== "win32" && process.getuid?.() !== 0) {
      const secret = join(home, "secret.json");
      writeFileSync(secret, policy({}), { mode: 0o000 });
      const { code, errors } = await refusedStart(home, { ADE_POLICY_FILE: secret });
      expect(errors).toContain("ermission denied");
      expect(code).toBe(1);
    }
  } else if (NATIVE) {
    uninstall();
    nativePolicy(home, "{");
    const source = WINDOWS ? "Registry Policy" : PREFERENCES;
    expect(await refusedStart(home, {})).toMatchObject({ code: 1, errors: expect.stringContaining(source) });
    nativePolicy(home, policy({}));
    const both = await refusedStart(home, policyFile(home, policy({})));
    expect(both).toMatchObject({ code: 1, errors: expect.stringContaining("Choose one source") });
    uninstall();
  }
  // Without the desktop in `clients` there is no window to say it in. A start as the user makes it, without a
  // debugging port, sends its output through the log as well.
  const denial = `${OWNER} does not allow the Agent desktop app on this computer.`;
  const env = policyFile(home, policy({ limits: { clients: ["remote"] } }));
  for (const args of [["--remote-debugging-port=0"], []]) {
    const { code, errors } = await refusedStart(home, env, args);
    expect(errors).toContain(denial);
    expect(code).toBe(1);
  }
  const broken = await refusedStart(home, policyFile(home, "{"), []);
  expect(broken).toMatchObject({ code: 1, errors: expect.stringContaining("EOF") });
  const log = readFileSync(join(home, ".agents", "app", "ade.log"), "utf8");
  expect(log).toContain(denial);
  expect(log).toContain("EOF");
});

test("every hard limit is refused by the app and explained on its page", async ({ launch }) => {
  test.setTimeout(120_000);
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  execFileSync("git", ["init", "-q", "-b", "main", repo]);
  writeFileSync(join(repo, "t3.json"), JSON.stringify({ worktreeLayout: { create: "echo made > made" } }));
  execFileSync("git", ["add", "."], { cwd: repo });
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.org", "commit", "-qm", "first"], { cwd: repo });
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  // The user had turned these on before the policy came.
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({ enablePreviewTunnel: true, telemetry: true }),
  );
  seedIndex(home, []);
  const env = policyFile(
    home,
    policy({
      limits: {
        maxRuntimeMode: "approval-required",
        clients: ["desktop"],
        webhookTasks: false,
        previewTunnel: false,
        worktreeLayoutCommands: false,
        linkedEnvironments: false,
        telemetry: false,
        browserCookieImport: false,
        providers: { allowedDrivers: ["codex"] },
        updates: { mode: "off" },
      },
    }),
  );
  const app = await launch(home, env);
  const { page } = app;
  const refused = (command: string, args: Record<string, unknown> = {}) =>
    invoke(page, command, args).then(
      () => `${command} was allowed`,
      (error: unknown) => String(error),
    );

  // clients
  expect(await refused("client_access_enable", { enabled: true })).toContain(OWNER);
  let shown = await settings(page, "access");
  await expect(shown).toContainText(`${OWNER} turned client access off on this computer.`);
  await expect(shown.getByRole("switch", { name: "Client access" })).toBeDisabled();

  // linkedEnvironments
  expect(await refused("linked_hosts_enable", { enabled: true })).toContain(
    `${OWNER} turns linked environments off on this computer.`,
  );

  // webhookTasks
  expect(await refused("automation_settings", { patch: { webhooks: true } })).toContain(
    `${OWNER} turned webhook tasks off.`,
  );

  // previewTunnel
  expect(await invoke(page, "browser_forward", { id: "none", action: "list", port: null })).toMatchObject({
    items: [],
    reason: `${OWNER} turned preview tunnels off.`,
  });

  // browserCookieImport: the menu says whose policy it is, and a call past it finds no browser and reads none.
  const cookies = `${OWNER}'s policy does not allow importing browser cookies.`;
  shown = await settings(page, "browser");
  await shown.getByRole("button", { name: "Add profile" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Blank profile", cookies]);
  await expect(page.getByRole("menuitem", { name: cookies })).toBeDisabled();
  await page.keyboard.press("Escape");
  expect(await invoke(page, "browser_import_sources", { only: null })).toEqual({ deniedBy: OWNER, sources: [] });
  const wanted = { source: "firefox", directory: home, profile: "default" };
  expect(await refused("browser_import_cookies", wanted)).toContain(cookies);

  // worktreeLayoutCommands: approved or not, the project's command does not run.
  await invoke(page, "worktree_approve", { project: repo, kind: "worktreeLayout.create", script: "echo made > made" });
  expect(await refused("start_in_worktree", { project: repo, consent: null, prHead: null })).toContain(
    `${OWNER} turned worktreeLayout.create off.`,
  );
  expect(existsSync(join(repo, "made"))).toBe(false);

  // telemetry
  expect(await invoke(page, "feedback_settings")).toMatchObject({
    effective_mode: "off",
    off_because: `${OWNER} turns telemetry off`,
  });

  // providers.allowedDrivers, and what maxRuntimeMode locks in a provider that is allowed
  const providers = (await invoke(page, "providers_view")) as { providers: { id: string }[]; max_mode: string };
  expect(providers.max_mode).toBe("ask");
  expect(providers.providers.map((entry) => entry.id)).toEqual(["codex"]);
  const { profile } = (await invoke(page, "provider_profile", { id: "codex", account: "" })) as {
    profile: Record<string, unknown>;
  };
  for (const change of [{ binaryPath: process.execPath }, { launchArgs: ["--yolo"] }])
    expect(
      await refused("provider_save_profile", { id: "codex", account: "", value: { ...profile, ...change } }),
    ).toContain(`${OWNER} limits the permission mode, which locks the program and launch arguments.`);
  expect(await refused("provider_profile", { id: "claudeAgent", account: "" })).toContain(
    `${OWNER} turned this provider off.`,
  );
  expect(await refused("start_session", { command: ["claude-agent-acp"], cwd: "" })).toContain(
    `${OWNER} does not allow this provider.`,
  );
  // Each way to add or change a provider says who holds it.
  const held: [string, Record<string, unknown>, string][] = [
    [
      "provider_acp_registry",
      { request: { action: "install", id: "sample", version: "1.0.0", confirmed: true } },
      "ACP agents",
    ],
    ["provider_chatgpt", { account: "", action: "connect" }, "Codex accounts"],
    ["provider_opencode_update", { confirmed: true }, "OpenCode"],
    ["provider_fx_update", { confirmed: true }, "fx"],
  ];
  for (const [command, args, what] of held) expect(await refused(command, args)).toContain(`${OWNER} manages ${what}.`);
  shown = await settings(page, "providers");
  await expect(shown).toContainText("The policy lets a session run in ask mode at most");
  await expect(shown.getByText("Managed by Orchard.").first()).toBeVisible();
  await expect(shown.getByRole("textbox", { name: "Binary path" })).toBeDisabled();

  // updates.mode
  expect(await refused("update_check")).toContain(`${OWNER} manages updates.`);
  expect(await refused("update_set_channel", { channel: "latest" })).toContain(OWNER);
  shown = await settings(page, "about");
  await expect(shown.getByTestId("update-status")).toContainText(`${OWNER} manages updates.`);
  await expect(shown.getByTestId("cli-update-status")).toContainText(`${OWNER} manages CLI updates.`);
  await expect(shown.getByRole("combobox", { name: "Update channel" })).toBeDisabled();
  await expect(shown.getByRole("button", { name: "Check for updates" })).toBeDisabled();
  await app.quit();
  // The user's own choices stay in the file for the day the policy goes away.
  expect(JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8"))).toMatchObject({
    enablePreviewTunnel: true,
    telemetry: true,
  });
});

test("HOST-08: a managed computer lists, adds, checks and sets up no WSL distribution", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, []);
  const app = join(home, ".agents", "app");
  mkdirSync(app, { recursive: true });
  // Added before the policy came.
  const kept = { hosts: { "wsl:Ubuntu": { route: { kind: "wsl", distro: "Ubuntu" } } } };
  writeFileSync(join(app, "environments.json"), JSON.stringify(kept));
  // A policy about something else: none of it would hold inside a distribution.
  const { page, quit } = await launch(home, policyFile(home, policy({})));
  const why = `${OWNER} turned WSL off on this computer.`;
  const refused = (command: string, args: Record<string, unknown> = {}) =>
    invoke(page, command, args).then(
      () => `${command} was allowed`,
      (error: unknown) => String(error),
    );
  const route = { kind: "wsl", distro: "Debian" };
  expect(await refused("environment_wsl_distros")).toContain(why);
  expect(await refused("environment_add_route", { route, label: "" })).toContain(why);
  expect(await refused("environment_set_route", { id: "studio", route })).toContain(why);
  for (const kind of ["check", "service_install", "service_restart", "service_uninstall", "agent_update"])
    expect(await refused("environment_plan", { action: { kind, id: "wsl:Ubuntu" } }), kind).toContain(why);
  expect(JSON.parse(readFileSync(join(app, "environments.json"), "utf8"))).toMatchObject(kept);

  const shown = await settings(page, "environments");
  await shown.getByRole("button", { name: "Add environment" }).click();
  const add = page.getByRole("dialog", { name: "Add environment" });
  await expect(add.getByRole("tab", { name: "SSH" })).toBeVisible();
  const tab = add.getByRole("tab", { name: "WSL" });
  if (WINDOWS) {
    await tab.click();
    await expect(add.getByRole("alert")).toContainText(why);
    await expect(add.getByRole("list", { name: "WSL distributions" }).getByRole("listitem")).toHaveCount(0);
  } else await expect(tab).toHaveCount(0);
  await quit();
});

test("a policy with its own release feed, no pre-release channel and local browsers alone leaves the rest usable", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, []);
  // The organization's feed, which hears each connection's first bytes and hangs up.
  const asked: Buffer[] = [];
  const feed = createServer((socket) => {
    socket.on("error", () => {});
    socket.once("data", (data: Buffer) => {
      asked.push(data);
      socket.destroy();
    });
  });
  await new Promise<void>((done) => feed.listen(0, "127.0.0.1", done));
  const feedUrl = `https://127.0.0.1:${(feed.address() as AddressInfo).port}/agent`;
  const env = policyFile(
    home,
    policy({ limits: { clients: ["desktop", "local-browser"], updates: { allowNightly: false, feedUrl } } }),
  );
  const app = await launch(home, env);
  const { page } = app;
  await expect(invoke(page, "update_set_channel", { channel: "pre-release" })).rejects.toThrow(
    /Orchard \(https:\/\/example.org\/help\) does not allow this update channel/,
  );
  let shown = await settings(page, "about");
  await expect(shown).toContainText("Managed by Orchard.");
  // Where a build updates itself, it asks that feed over TLS (a handshake starts with 22) and says so.
  const updates = (await invoke(page, "update_state")) as { status: string };
  if (updates.status !== "disabled") {
    await shown.getByRole("button", { name: "Check for updates" }).click();
    await expect(shown.getByTestId("update-status")).toContainText("Cannot reach your organization's release feed");
    expect(asked[0]![0]).toBe(22);
  }
  await shown.getByRole("combobox", { name: "Update channel" }).click();
  await expect(page.getByRole("option", { name: "Pre-release" })).toHaveAttribute("aria-disabled", "true");
  await expect(page.getByRole("option", { name: "Off", exact: true })).not.toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");

  const view = (await invoke(page, "client_access_enable", { enabled: true })) as ClientAccessView;
  expect(view.running).toBe(true);
  expect(view.restricted).toBe(`${OWNER} allows client access through this computer's own address only.`);
  await expect(invoke(page, "client_access_add_address", { url: "https://orchard.ts.net" })).rejects.toThrow(/Orchard/);
  if (view.network.addresses.length > 0) {
    const networks = view.network.addresses.map((address) => address.network);
    await expect(invoke(page, "client_access_set_networks", { networks })).rejects.toThrow(/Orchard/);
    expect(((await invoke(page, "client_access_view")) as ClientAccessView).network.enabled).toBe(false);
  }
  expect(
    await invoke(page, "client_access_pair", { label: "Browser", scopes: ["orchestration:read"], address: null }),
  ).toMatchObject({ address: view.local });
  expect((await fetch(`${view.local}/client/v1/ping`)).ok).toBe(true);
  shown = await settings(page, "access");
  await expect(shown).toContainText("allows client access through this computer's own address only.");
  await app.quit();
  feed.close();
});

// An ACP agent and a program in a terminal, each writing down that it ran and what it was asked.
const AGENT = String.raw`
const fs = require("node:fs");
const log = process.argv[2];
const note = (line) => fs.appendFileSync(log, line + "\n");
note("started");
if (process.argv[3] === "acp") {
  const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
  const modes = { currentModeId: "ask", availableModes: [{ id: "ask", name: "Ask" }, { id: "full-access", name: "Full access" }] };
  require("node:readline").createInterface({ input: process.stdin }).on("line", (line) => {
    const { id, method, params } = JSON.parse(line);
    if (id === undefined) return;
    note(method + (params && params.modeId ? " " + params.modeId : ""));
    if (method === "initialize") return send({ id, result: { protocolVersion: 1, agentCapabilities: {} } });
    if (method === "session/new") return send({ id, result: { sessionId: "s", modes } });
    if (method === "session/prompt") return send({ id, result: { stopReason: "end_turn" } });
    send({ id, result: {} });
  });
} else setInterval(() => {}, 1000);
`;

test("a session set to start in full access under a limit of ask ends in an error before any prompt", async ({
  launch,
}) => {
  test.skip(WINDOWS, "The stand-in agents use POSIX launchers; ipc::state's tests cover the refusal there.");
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  writeFileSync(join(home, "agent.cjs"), AGENT);
  const script = (name: string, kind: string) =>
    writeFileSync(
      join(bin, name),
      `#!/bin/sh\nexec "${process.execPath}" "${join(home, "agent.cjs")}" "${join(home, `${kind}.log`)}" ${kind}\n`,
      { mode: 0o755 },
    );
  script("claude-agent-acp", "acp");
  script("claude", "terminal");
  const ran = (kind: string) =>
    existsSync(join(home, `${kind}.log`))
      ? readFileSync(join(home, `${kind}.log`), "utf8")
          .trim()
          .split("\n")
      : [];
  seedIndex(home, [
    { id: "acp", title: "Apple", command: ["claude-agent-acp"], cwd: home, updated: 2 },
    { id: "tui", title: "Pear", command: ["terminal", "claude"], cwd: home, updated: 1 },
  ]);
  const saved = join(home, ".agents", "app", "settings.json");
  writeFileSync(saved, JSON.stringify({ agents: { "Claude Code": { mode: "full-access" } } }));
  const env = policyFile(home, policy({ limits: { maxRuntimeMode: "approval-required" } }));
  const app = await launch(home, { ...env, PATH: `${bin}:/usr/bin:/bin:/usr/sbin:/sbin`, SHELL: "/bin/sh" });
  const { page } = app;
  const chat = page.locator('[data-session="acp"]').first();
  await chat.click();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  await message.fill("Count the apples");
  await message.press("Enter");
  await expect(page.getByRole("alert").filter({ hasText: "limited to ask" }).first()).toBeVisible();
  expect(ran("acp")).toContain("session/new");
  expect(ran("acp").filter((line) => line.includes("full-access") || line === "session/prompt")).toEqual([]);
  expect(readSession(home, "acp").filter((record) => (record.event as { type: string }).type === "turn_start")).toEqual(
    [],
  );

  // A program in a terminal sets its own permissions, so under a limit it is not started at all.
  await page.locator('[data-session="tui"]').first().click();
  await expect(page.getByText("where Agent cannot keep the ask permission limit").first()).toBeVisible();
  expect(ran("terminal")).toEqual([]);
  await app.quit();
});
