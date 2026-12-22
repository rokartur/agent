// Environments, end to end, on a network and a home the test owns. Nothing here reaches the developer's tailnet,
// ssh configuration, launchd or real hosts:
//
// - `tailscale` and `launchctl` are scripts on the app's PATH. `tailscale` prints a status file of the test; any other
//   verb than `status` and `whois` fails and is logged, so an `up`, `serve` or `funnel` would show. `launchctl` keeps
//   the loaded jobs in a folder of the test home and starts the plist's program itself, which is the real
//   `agent serve --tailnet` of the built CLI.
// - The other computer is a second home on this machine, reached through an `sshd` the test starts on 127.0.0.1 with
//   its own host key, one authorized key and a forced command that pins HOME and PATH to that home.
// - The listener refuses a connection from its own address, as a tailnet listener must. A relay of the test, on
//   loopback only, gives the connection another local source address, which is all another computer differs by here.
//
// Only macOS is simulated: there `agent service` talks to `launchctl`. The first test needs none of it and runs
// everywhere.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { relay, otherAddress } from "./machine-loopback";
import { userInfo } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { Page } from "@playwright/test";
import type { EnvironmentsView_Serialize, HandoffView, JobEvent, Plan } from "../src/environment-bindings";
import { expect, invoke, newHome, seedIndex, test } from "./app";

type View = EnvironmentsView_Serialize;

const mac = process.platform === "darwin";
const cli = resolve(process.env.ADE_AGENT_CLI || "../../cli/target/debug/agent");
const SSHD = "/usr/sbin/sshd";
const SYSTEM_PATH = "/usr/bin:/bin:/usr/sbin:/sbin";
const LABEL = "com.rokartur.agent.tailnet";
const OWNER = 7;
const LOGIN = "tester@example.com";
// The secret the test types into the window. It must reach ssh and appear nowhere else.
const PASSPHRASE = `e2e-secret-${process.pid}-${Date.now()}`;

const call = <T>(app: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(app, command, args) as Promise<T>;
async function openEnvironments(app: Page) {
  await app.keyboard.press("ControlOrMeta+Comma");
  const pages = app.getByRole("navigation", { name: "Settings pages" });
  const button = pages.getByRole("button", { name: "Environments", exact: true });
  await button.click();
  await expect(button).toHaveAttribute("aria-current", "page");
}

const refused = (app: Page, command: string, args: Record<string, unknown> = {}) =>
  call(app, command, args).then(
    () => "",
    (error: unknown) => String(error instanceof Error ? error.message : error),
  );
const json = (path: string) => JSON.parse(readFileSync(path, "utf8")) as Record<string, unknown>;
const settings = (home: string) => json(join(home, ".agents", "settings.json"));
const lines = (path: string) => (existsSync(path) ? readFileSync(path, "utf8").split("\n").filter(Boolean) : []);

function script(path: string, text: string) {
  writeFileSync(path, text);
  chmodSync(path, 0o755);
}

function freePort() {
  return new Promise<number>((done, failed) => {
    const probe = createServer();
    probe.once("error", failed);
    probe.listen(0, "127.0.0.1", () => {
      const address = probe.address();
      probe.close(() => done(typeof address === "object" && address ? address.port : 0));
    });
  });
}

function answers(port: number, host = "127.0.0.1") {
  return new Promise<boolean>((done) => {
    const socket = connect({ port, host });
    socket.setTimeout(500, () => done(false));
    socket.once("connect", () => done(true)).once("error", () => done(false));
    socket.once("close", () => socket.destroy());
  });
}

type Peer = { name: string; os?: string; online?: boolean; user?: number; tags?: string[] };

function tailscaleStatus(self: string, address: string, peers: Peer[]) {
  const node = (peer: Peer, at: number) => ({
    ID: `n${at}`,
    HostName: peer.name,
    DNSName: `${peer.name}.test-tailnet.ts.net.`,
    OS: peer.os ?? "macOS",
    UserID: peer.user ?? OWNER,
    TailscaleIPs: ["127.0.0.1"],
    Online: peer.online ?? true,
    ...(peer.tags ? { Tags: peer.tags } : {}),
  });
  return {
    Version: "1.80.0-e2e",
    BackendState: "Running",
    Self: { ...node({ name: self }, 0), TailscaleIPs: [address] },
    MagicDNSSuffix: "test-tailnet.ts.net",
    User: { [OWNER]: { ID: OWNER, LoginName: LOGIN }, 8: { ID: 8, LoginName: "eve@example.com" } },
    Peer: Object.fromEntries(peers.map((peer, at) => [`nodekey:${at + 1}`, node(peer, at + 1)])),
  };
}

type Machine = { home: string; state: string; bin: string; path: string; port: number };

/** A computer of the test: a home with the CLI's settings, and a PATH whose `agent`, `tailscale` and `launchctl` stay inside it. */
function machine(
  home: string,
  self: string,
  port: number,
  peers: Peer[] = [],
  more: Record<string, unknown> = {},
  // The address Tailscale gives this computer, where its listener binds.
  address = "127.0.0.1",
): Machine {
  const state = join(home, ".harness");
  const bin = join(state, "bin");
  mkdirSync(join(state, "launchd"), { recursive: true });
  mkdirSync(bin, { recursive: true });
  mkdirSync(join(home, ".agents"), { recursive: true });
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ tailnet_port: port, ...more }, null, 2));
  writeFileSync(join(state, "tailscale-status.json"), JSON.stringify(tailscaleStatus(self, address, peers)));
  // Whoever connects is the test's own other computer: every address is loopback or this machine's.
  const whois = { Node: { Name: "peer.test-tailnet.ts.net." }, UserProfile: { ID: OWNER, LoginName: LOGIN } };
  writeFileSync(join(state, "whois.json"), JSON.stringify(whois));
  script(
    join(bin, "tailscale"),
    `#!/bin/sh
S='${state}'
echo "$*" >> "$S/tailscale.calls"
case "$1" in
  status) exec cat "$S/tailscale-status.json" ;;
  whois) exec cat "$S/whois.json" ;;
esac
echo "the test's tailscale does not $1" >&2
exit 64
`,
  );
  // The real CLI behind a PATH that starts in this folder, however the shell that ran it ordered its own.
  script(
    join(bin, "agent"),
    `#!/bin/sh
echo "$*" >> '${state}/agent.calls'
PATH='${bin}':$PATH
export PATH
exec '${cli}' "$@"
`,
  );
  script(
    join(bin, "launchctl"),
    `#!/bin/sh
# launchd for one test home: a loaded job is a file here, a running one a pid file beside it.
S='${state}/launchd'
echo "$*" >> '${state}/launchctl.calls'
verb=$1
shift
[ "$1" = "-k" ] && shift
alive() { [ -f "$S/$1.pid" ] && kill -0 "$(cat "$S/$1.pid")" 2>/dev/null; }
stop() {
  alive "$1" && kill "$(cat "$S/$1.pid")" 2>/dev/null
  n=0
  while alive "$1" && [ $n -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
  rm -f "$S/$1.pid"
}
start() {
  file=$(cat "$S/$1.plist")
  path=$(/usr/bin/plutil -extract EnvironmentVariables.PATH raw -o - "$file")
  log=$(/usr/bin/plutil -extract StandardErrorPath raw -o - "$file")
  set --
  i=0
  while arg=$(/usr/bin/plutil -extract "ProgramArguments.$i" raw -o - "$file" 2>/dev/null); do
    set -- "$@" "$arg"
    i=$((i + 1))
  done
  PATH=$path nohup "$@" >> "$log" 2>&1 < /dev/null &
  echo $! > "$S/$label.pid"
}
case "$verb" in
  print)
    label=\${1##*/}
    [ -f "$S/$label.plist" ] || { echo "Could not find service \\"$label\\" in domain for user gui" >&2; exit 113; }
    echo "$1 = {"
    alive "$label" && echo "	pid = $(cat "$S/$label.pid")"
    echo "}"
    ;;
  bootstrap)
    label=$(/usr/bin/plutil -extract Label raw -o - "$2") || exit 1
    [ -f "$S/$label.plist" ] && { echo "Bootstrap failed: 5: Input/output error" >&2; exit 5; }
    echo "$2" > "$S/$label.plist"
    start "$label"
    ;;
  bootout)
    label=\${1##*/}
    [ -f "$S/$label.plist" ] || { echo "Boot-out failed: 3: No such process" >&2; exit 3; }
    stop "$label"
    rm -f "$S/$label.plist"
    ;;
  kickstart)
    label=\${1##*/}
    [ -f "$S/$label.plist" ] || { echo "Could not find service" >&2; exit 113; }
    stop "$label"
    start "$label"
    ;;
  *)
    echo "the test's launchctl does not $verb" >&2
    exit 64
    ;;
esac
`,
  );
  // A login shell reorders PATH (path_helper puts /bin first); this puts the test's programs back in front.
  writeFileSync(join(home, ".profile"), `PATH='${bin}':$PATH\nexport PATH\n`);
  return { home, state, bin, port, path: `${bin}:${SYSTEM_PATH}` };
}

const listenerPid = (computer: Machine) => {
  const file = join(computer.state, "launchd", `${LABEL}.pid`);
  return existsSync(file) ? Number(readFileSync(file, "utf8")) : 0;
};
const alive = (pid: number) => {
  if (!pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

/** Ends what the test's launchd started, should a test fail before it stops it. */
function reap(computer: Machine) {
  const pid = listenerPid(computer);
  if (alive(pid)) process.kill(pid, "SIGKILL");
}

/** The developer's own listener, which no test may touch: its pid, or what launchctl says when there is none. */
function realListener() {
  try {
    const printed = execFileSync("/bin/launchctl", ["print", `gui/${userInfo().uid}/${LABEL}`], { encoding: "utf8" });
    return /^\s*pid = (\d+)/m.exec(printed)?.[1] ?? "loaded, not running";
  } catch {
    return "not loaded";
  }
}

type Sshd = { port: number; dir: string; restart: (newKey: boolean) => Promise<void>; stop: () => void };

/** An `sshd` of the test on 127.0.0.1: one authorized key, no forwarding, every command run inside `box`. */
async function startSshd(dir: string, box: Machine, publicKey: string): Promise<Sshd> {
  mkdirSync(dir, { recursive: true });
  const port = await freePort();
  writeFileSync(join(dir, "authorized_keys"), publicKey);
  script(
    join(dir, "force"),
    `#!/bin/sh
HOME='${box.home}'
SHELL=/bin/sh
PATH='${box.path}'
export HOME SHELL PATH
unset SSH_AUTH_SOCK
cd "$HOME" || exit 1
echo "$SSH_ORIGINAL_COMMAND" >> '${dir}/commands'
exec /bin/sh -c "$SSH_ORIGINAL_COMMAND"
`,
  );
  writeFileSync(
    join(dir, "config"),
    [
      `Port ${port}`,
      "ListenAddress 127.0.0.1",
      `HostKey ${join(dir, "host_key")}`,
      `PidFile ${join(dir, "pid")}`,
      `AuthorizedKeysFile ${join(dir, "authorized_keys")}`,
      "StrictModes no",
      "UsePAM no",
      "PasswordAuthentication no",
      "KbdInteractiveAuthentication no",
      "AllowTcpForwarding no",
      "AllowAgentForwarding no",
      "X11Forwarding no",
      `ForceCommand ${join(dir, "force")}`,
      "",
    ].join("\n"),
  );
  let child: ChildProcess | null = null;
  const restart = async (newKey: boolean) => {
    child?.kill("SIGKILL");
    await expect.poll(() => answers(port)).toBe(false);
    if (newKey) {
      for (const file of ["host_key", "host_key.pub"])
        if (existsSync(join(dir, file))) execFileSync("rm", [join(dir, file)]);
      execFileSync("ssh-keygen", ["-q", "-t", "ed25519", "-N", "", "-f", join(dir, "host_key")]);
    }
    child = spawn(SSHD, ["-D", "-e", "-f", join(dir, "config")], { stdio: ["ignore", "ignore", "ignore"] });
    await expect.poll(() => answers(port), { message: "the test's sshd listens" }).toBe(true);
  };
  await restart(true);
  return { port, dir, restart, stop: () => child?.kill("SIGKILL") };
}

/** Confirms the plan the window shows, whose effects Rust worded. */
async function confirmPlan(app: Page, title: string, button = "Continue") {
  const dialog = app.getByRole("dialog", { name: title });
  await expect(dialog.getByRole("list", { name: "What this does" }).getByRole("listitem").first()).toBeVisible();
  const effects = await dialog.getByRole("list", { name: "What this does" }).getByRole("listitem").allTextContents();
  await dialog.getByRole("button", { name: button, exact: true }).click();
  return effects;
}

/** Answers what `ssh` asks in the job's dialog until the job ends; resolves with its last line. */
async function finishJob(app: Page, title: string, answer: { trust?: boolean; secret?: string } = {}) {
  const dialog = app.getByRole("dialog", { name: title });
  const done = dialog.getByRole("button", { name: "Done", exact: true });
  const trust = dialog.getByRole("button", { name: "Trust this host" });
  const decline = dialog.getByRole("button", { name: "Decline" });
  const secret = dialog.locator('input[type="password"]');
  const asked: string[] = [];
  for (let step = 0; step < 12; step++) {
    await expect(done.or(trust).or(secret).first()).toBeVisible({ timeout: 45_000 });
    if (await done.isVisible()) break;
    if (await trust.isVisible()) {
      asked.push(await dialog.getByRole("region", { name: "Question from ssh" }).locator("pre").innerText());
      await (answer.trust === false ? decline : trust).click();
      await expect(trust).toBeHidden();
    } else {
      asked.push("secret");
      expect(await secret.getAttribute("type")).toBe("password");
      await secret.fill(answer.secret ?? "");
      await dialog.getByRole("button", { name: "Send", exact: true }).click();
      await expect(secret).toBeHidden();
    }
  }
  const ok = (await dialog.getByRole("alert").count()) === 0;
  const message = await dialog.locator('[role="status"], [role="alert"]').last().innerText();
  const output = await dialog.getByRole("log", { name: "Output" }).innerText();
  await done.click();
  await expect(dialog).toBeHidden();
  return { ok, message, output, asked };
}

const row = (app: Page, label: string) =>
  app.getByRole("list", { name: "Environments" }).getByRole("listitem", { name: label, exact: true });

async function manage(app: Page, label: string, button: string) {
  const toggle = row(app, label).getByRole("button", { name: `Manage ${label}` });
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await row(app, label).getByRole("button", { name: button, exact: true }).click();
}

async function refresh(app: Page) {
  await app.getByRole("button", { name: "Refresh", exact: true }).click();
  await expect(app.getByRole("button", { name: "Refresh", exact: true })).toBeEnabled({ timeout: 30_000 });
  await expect(app.getByText(/^Checked /)).toBeVisible();
}

/** Every file under `dir`, for a search of what was written. */
function files(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    return entry.isDirectory() ? files(path) : entry.isFile() ? [path] : [];
  });
}

test("the list is two local files: changes are checked, written for the CLI, and a host action runs only from its ticket", async ({
  launch,
}) => {
  const home = newHome();
  mkdirSync(join(home, ".agents"), { recursive: true });
  const written = { environments: ["mini"], default_environment: "mini", from_a_newer_agent: { kept: true } };
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify(written));
  const { page: app, quit } = await launch(home);

  // Reading the page asks no one: nothing was probed, and a saved host is listed while its state is unknown.
  const first = await call<View>(app, "environments_view");
  expect(first.checked).toBeNull();
  expect(first.local).toMatchObject({ tailscale: null, serve_tailnet: false, listening: false, port: 24368 });
  expect(first.hosts).toMatchObject([
    { id: "mini", saved: true, is_default: true, online: false, listener: { kind: "unknown" } },
  ]);

  // A name is one DNS label; anything ssh or the CLI could read as an option is refused before a file changes.
  for (const name of ["-oProxyCommand=id", "studio.tail.ts.net", "local", "auto", "a b", ""])
    expect(await refused(app, "environment_save", { name }), name).toContain("Nothing was changed");
  expect(settings(home)).toEqual(written);

  const saved = await call<View>(app, "environment_save", { name: "studio" });
  expect(saved.hosts.map((host) => host.id)).toEqual(["mini", "studio"]);
  expect(settings(home)).toMatchObject({ environments: ["mini", "studio"], from_a_newer_agent: { kept: true } });
  if (process.platform !== "win32") expect(statSync(join(home, ".agents", "settings.json")).mode & 0o777).toBe(0o600);

  expect(await refused(app, "environment_default", { name: "ghost" })).toContain(
    "ghost is not one of your environments. The default is unchanged.",
  );
  expect(settings(home).default_environment).toBe("mini");
  await call(app, "environment_default", { name: "auto" });
  expect(settings(home).default_environment).toBe("auto");
  await call(app, "environment_default", { name: "studio" });
  // Forgetting the default host puts new sessions back on this computer: the CLI refuses a host it no longer offers.
  const forgotten = await call<View>(app, "environment_forget", { id: "studio" });
  expect(forgotten.default_environment).toBe("local");
  expect(settings(home)).toMatchObject({ environments: ["mini"], from_a_newer_agent: { kept: true } });
  expect(settings(home)).not.toHaveProperty("default_environment");

  // A route is an ssh destination and nothing else.
  for (const target of ["-oProxyCommand=id", "box; id", "a b", "@box", "box@"])
    expect(
      await refused(app, "environment_add_route", { route: { kind: "ssh", target }, label: "" }),
      target,
    ).toContain("not an ssh destination");
  const routed = await call<View>(app, "environment_add_route", {
    route: { kind: "ssh", target: "me@box.invalid" },
    label: "Build box",
  });
  expect(routed.hosts.find((host) => host.id === "ssh:me@box.invalid")).toMatchObject({
    kind: "ssh",
    name: null,
    label: "Build box",
    route: { kind: "ssh", target: "me@box.invalid" },
  });
  expect(
    await refused(app, "environment_add_route", { route: { kind: "ssh", target: "me@box.invalid" }, label: "" }),
  ).toContain("already listed");

  // Weights and the switch are this device's own, kept in its store and not in the CLI's settings.
  expect(await refused(app, "environment_weight", { id: "mini", weight: 33 })).toContain("Nothing was changed");
  await call(app, "environment_weight", { id: "mini", weight: 100 });
  const balanced = await call<View>(app, "environment_balancing", { enabled: true });
  expect(balanced).toMatchObject({ balancing: true });
  expect(balanced.hosts.find((host) => host.id === "mini")?.weight).toBe(100);
  expect(json(join(home, ".agents", "app", "environments.json"))).toMatchObject({ balancing: true });
  expect(settings(home)).not.toHaveProperty("balancing");

  // The command a session starts with is built in Rust, and only for a host the list offers.
  expect(await call<string[]>(app, "environment_launch", { id: "local" })).toEqual(["agent", "serve"]);
  expect(await call<string[]>(app, "environment_launch", { id: "mini" })).toEqual(["agent", "serve", "--on", "mini"]);
  expect(await refused(app, "environment_launch", { id: "ghost" })).toContain("not one of your environments");
  expect(await refused(app, "environment_launch", { id: "ssh:me@box.invalid" })).not.toBe("");

  // No action runs without a ticket the plan gave, and a ticket runs once.
  expect(await refused(app, "environment_run", { ticket: "made-up" })).toContain("already used or is unknown");
  expect(await refused(app, "environment_plan", { action: { kind: "service_install", id: "ghost" } })).toContain(
    "Nothing was changed",
  );
  // This app has no Agent CLI on its PATH, so it cannot turn the listener on and says so before anything runs.
  expect(await refused(app, "environment_plan", { action: { kind: "service_install", id: "local" } })).toContain(
    "Nothing was changed",
  );
  const plan = await call<Plan>(app, "environment_plan", { action: { kind: "check", id: "ssh:me@box.invalid" } });
  expect(plan).toMatchObject({ title: "Check Build box", confirm: false, danger: false });
  expect(plan.effects.join(" ")).toContain("No port is forwarded");

  expect(await call<HandoffView>(app, "environment_handoff", { session: "gone" })).toMatchObject({
    blocked: "This session no longer exists.",
    targets: [],
  });
  await quit();
});

test.describe("on a simulated tailnet", () => {
  test.skip(!mac, "the simulated launchd stands in for launchctl, which agent service uses on macOS only");
  test.skip(mac && !existsSync(cli), `the Agent CLI is not built at ${cli}`);
  // One app after another, each with a listener to start: more than the default minute on a loaded machine.
  test.setTimeout(240_000);

  const before = mac ? realListener() : "";
  const started: Machine[] = [];
  const cleanup: (() => void)[] = [];
  test.afterEach(() => {
    started.splice(0).forEach(reap);
    cleanup.splice(0).forEach((stop) => stop());
    // The developer's own listener is as it was: same pid, or as absent as before.
    expect(realListener()).toBe(before);
  });

  test("host shortcut shows offline computers and cycle skips them before confirmation", async ({ launch }) => {
    const here = machine(
      newHome(),
      "laptop",
      await freePort(),
      [{ name: "localhost" }, { name: "mini", online: false }],
      { environments: ["mini"] },
    );
    started.push(here);
    const project = join(here.home, "project");
    mkdirSync(project);
    seedIndex(here.home, [{ id: "local", title: "Local work", cwd: project, updated: 1, command: ["agent", "serve"] }]);
    mkdirSync(join(here.home, ".agents", "app"), { recursive: true });
    writeFileSync(
      join(here.home, ".agents", "app", "keybindings.json"),
      JSON.stringify([{ key: "mod+shift+u", command: "composer.cycleHost" }]),
    );
    const { page, quit } = await launch(here.home, { PATH: here.path });
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "local");
    const field = chat.getByRole("textbox", { name: "Message", exact: true });
    await field.fill("/env mini");
    await field.press("Enter");
    await expect(chat.getByText(/mini is offline/)).toBeVisible({ timeout: 30000 });
    await expect(chat).toHaveAttribute("data-thread", "local");
    await field.fill("");
    await page.keyboard.press("ControlOrMeta+Shift+h");
    const dialog = page.getByRole("dialog", { name: "Start a session on" });
    const offline = dialog.getByRole("button", { name: /mini/ });
    await expect(offline).toContainText("Offline", { timeout: 30000 });
    await expect(offline).toBeDisabled();
    await offline.evaluate((button: HTMLButtonElement) => button.click());
    await expect(dialog).toBeVisible();
    await expect(chat).toHaveAttribute("data-thread", "local");
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    await page.keyboard.press("ControlOrMeta+Shift+KeyU");
    await expect(dialog.getByRole("button", { name: /localhost/ })).toBeFocused({ timeout: 30000 });
    await expect(offline).toBeDisabled();
    await expect(chat).toHaveAttribute("data-thread", "local");
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(chat).not.toHaveAttribute("data-thread", "local");
    const session = await chat.getAttribute("data-thread");
    const sessions = await call<{ id: string; command: string[]; project: string }[]>(page, "sessions");
    expect(sessions.find((row) => row.id === session)).toMatchObject({
      command: ["agent", "serve", "--on", "localhost"],
      project,
    });
    await quit();
  });

  test("this computer accepts sessions only after a confirmed plan, and stops for good when access is taken back", async ({
    launch,
  }) => {
    const port = await freePort();
    const peers: Peer[] = [
      { name: "mini", online: false },
      { name: "phone", os: "iOS" },
      { name: "ci", os: "linux", tags: ["tag:ci"] },
      { name: "shared", os: "linux", user: 8 },
    ];
    const here = machine(newHome(), "laptop", port, peers, { from_a_newer_agent: 1 });
    started.push(here);
    const { page: app, quit } = await launch(here.home, { PATH: here.path });

    // Privacy: the page's first read runs no program at all.
    const first = await call<View>(app, "environments_view");
    expect(first.checked).toBeNull();
    expect(lines(join(here.state, "tailscale.calls"))).toEqual([]);
    expect(lines(join(here.state, "agent.calls"))).toEqual([]);

    await openEnvironments(app);
    await expect(app.getByText(/^Checked /)).toBeVisible({ timeout: 30_000 });
    await expect(app.getByTestId("local-status")).toHaveText("Not accepting");
    await expect(app.getByText(`Tailscale: ${LOGIN} · 127.0.0.1`)).toBeVisible();
    expect(await answers(port)).toBe(false);
    expect(settings(here.home)).not.toHaveProperty("serve_tailnet");

    // Who the listener would let in is on the page before it is turned on.
    const access = app.getByRole("region", { name: "Sharing & access" });
    await expect(access).toContainText("These devices would be let in if you turned it on.");
    await expect(access.getByRole("listitem").filter({ hasText: "Would be admitted" })).toHaveCount(2);
    await expect(access).toContainText("Refused: a tagged device");
    await expect(access).toContainText("Refused: logged in as eve@example.com");

    // Cancel changes nothing.
    await app.getByRole("button", { name: "Accept sessions…" }).click();
    const title = "Accept sessions on this computer";
    await expect(app.getByRole("dialog", { name: title })).toContainText("Nothing has changed yet");
    await app.getByRole("dialog", { name: title }).getByRole("button", { name: "Cancel" }).click();
    await expect(app.getByRole("dialog", { name: title })).toBeHidden();
    expect(settings(here.home)).not.toHaveProperty("serve_tailnet");
    expect(lines(join(here.state, "launchctl.calls"))).toEqual([]);

    await app.getByRole("button", { name: "Accept sessions…" }).click();
    const effects = await confirmPlan(app, title);
    expect(effects.join("\n")).toContain(`port ${port}`);
    expect(effects.join("\n")).toContain(`signed in to Tailscale as ${LOGIN}: 2 now`);
    expect(effects.join("\n")).toContain("on no other network");
    const installed = await finishJob(app, title);
    expect(installed, installed.output).toMatchObject({ ok: true });
    expect(installed.message).toContain("accepts sessions from your other computers");

    // The real listener of the CLI runs, bound to the Tailscale address only, and the page says so.
    await expect(app.getByTestId("local-status")).toHaveText("Accepting sessions", { timeout: 30_000 });
    const pid = listenerPid(here);
    expect(alive(pid)).toBe(true);
    expect(await answers(port)).toBe(true);
    expect(settings(here.home)).toMatchObject({ serve_tailnet: true, tailnet_port: port, from_a_newer_agent: 1 });
    const log = readFileSync(join(here.home, ".agents", "tailnet.log"), "utf8");
    expect(log).toContain(`Accepting ${LOGIN}'s computers on port ${port} of 127.0.0.1.`);

    // Restart is a new process on the same port.
    await app.getByRole("button", { name: "Restart listener…" }).click();
    await confirmPlan(app, "Restart this computer's listener");
    expect(await finishJob(app, "Restart this computer's listener")).toMatchObject({ ok: true });
    await expect.poll(() => alive(listenerPid(here)) && listenerPid(here) !== pid).toBe(true);
    await expect.poll(() => answers(port)).toBe(true);
    expect(alive(pid)).toBe(false);

    // Taking access back stops the listener, removes it from startup and turns the setting off, and it is checked.
    await app.getByRole("button", { name: "Stop accepting…" }).click();
    const stop = "Stop accepting sessions on this computer";
    const stopEffects = await confirmPlan(app, stop, "Stop accepting");
    expect(stopEffects.join("\n")).toContain("serve_tailnet");
    const stopped = await finishJob(app, stop);
    expect(stopped, stopped.output).toMatchObject({ ok: true });
    await expect(app.getByTestId("local-status")).toHaveText("Not accepting", { timeout: 30_000 });
    expect(alive(listenerPid(here))).toBe(false);
    expect(await answers(port)).toBe(false);
    expect(settings(here.home)).toMatchObject({ serve_tailnet: false, from_a_newer_agent: 1 });
    expect(existsSync(join(here.home, "Library", "LaunchAgents", `${LABEL}.plist`))).toBe(false);
    // With the setting off the CLI refuses to listen even when started by hand.
    const byHand = spawn(join(here.bin, "agent"), ["serve", "--tailnet"], {
      env: { PATH: here.path, HOME: here.home },
      stdio: ["ignore", "ignore", "pipe"],
    });
    let said = "";
    byHand.stderr.on("data", (chunk: Buffer) => (said += chunk.toString()));
    await new Promise((done) => byHand.once("exit", done));
    expect(said).toContain("serve_tailnet");
    expect(await answers(port)).toBe(false);

    // Tailscale was only read: no verb that changes it or publishes anything was run.
    const verbs = new Set(lines(join(here.state, "tailscale.calls")).map((line) => line.split(" ")[0]));
    expect([...verbs].sort()).toEqual(["status"]);
    await quit();
  });

  test("HOST-07: SSH prompts separately for a password and a verification code, cancellation clears the fields", async ({
    launch,
  }) => {
    const here = machine(newHome(), "laptop", await freePort());
    started.push(here);
    seedIndex(here.home, [{ id: "a", title: "A", cwd: here.home, updated: 1, command: [] }]);
    // A fake client uses OpenSSH's real askpass interface, no credentials or remote connections.
    script(
      join(here.bin, "ssh"),
      `#!/bin/sh
[ "$1" = "-G" ] && exit 0
case "$*" in *"-- tester@box.invalid sh") ;; *) exit 255;; esac
password=$("$SSH_ASKPASS" "Fixture password") || exit 255
[ -n "$password" ] || exit 255
code=$("$SSH_ASKPASS" "Fixture verification code") || exit 255
[ -n "$code" ] && [ "$password" != "$code" ] || exit 255
echo agent-env:os=Linux
echo agent-env:arch=aarch64
`,
    );
    const { page, quit } = await launch(here.home, { PATH: here.path, SSH_AUTH_SOCK: "" }, { inheritEnv: false });
    await openEnvironments(page);
    await expect(page.getByText(/^Checked /)).toBeVisible({ timeout: 30000 });
    await page.getByRole("button", { name: "Add environment" }).click();
    const add = page.getByRole("dialog", { name: "Add environment" });
    await add.getByRole("tab", { name: "SSH" }).click();
    await add.getByLabel("Host or SSH alias").fill("tester@box.invalid");
    await add.getByRole("button", { name: "Add and check" }).click();
    const dialog = page.getByRole("dialog", { name: "Check tester@box.invalid" });
    const pass = dialog.getByLabel("Fixture password", { exact: true });
    const code = dialog.getByLabel("Fixture verification code", { exact: true });
    const send = dialog.getByRole("button", { name: "Send", exact: true });
    const done = dialog.getByRole("button", { name: "Done", exact: true });
    const example = "sample-" + Date.now();
    const next = example + "-second";
    for (const cancel of [true, false]) {
      await expect(pass).toHaveAttribute("type", "password");
      await expect(pass).toHaveValue("");
      await pass.fill(example);
      await send.click();
      await expect(code).toHaveAttribute("type", "password");
      await expect(code).toHaveValue("");
      await code.fill(next);
      if (cancel) {
        await dialog.getByRole("button", { name: "Decline" }).click();
        await expect(dialog.getByRole("alert")).toBeVisible();
        await done.click();
        await manage(page, "tester@box.invalid", "Check");
      } else {
        await send.click();
        await expect(dialog.getByRole("status")).toContainText("Linux aarch64");
        await done.click();
      }
    }
    for (const job of await call<{ job: string }[]>(page, "environment_jobs")) {
      const events = await call<JobEvent[]>(page, "environment_job_events", { job: job.job, after: 0 });
      expect(JSON.stringify(events)).not.toContain(example);
    }
    await quit();
  });

  test("another computer is checked and set up over ssh with its key confirmed, serves sessions over the tailnet, and is stopped again", async ({
    launch,
  }) => {
    test.skip(!existsSync(SSHD), "no sshd to start for the test");
    const source = await otherAddress();
    test.skip(!source, "no second local address to connect from, so the listener would see its own");
    const [clientPort, boxPort] = [await freePort(), await freePort()];
    const box = machine(newHome(), "localhost", boxPort);
    // `mini` is saved, so it stays listed while it is offline; `localhost` is offered because it is online.
    // This computer's own tailnet address is the one the relay connects from, where nothing listens.
    const here = machine(
      newHome(),
      "laptop",
      clientPort,
      [{ name: "localhost" }, { name: "mini", online: false }],
      { environments: ["mini"] },
      source!,
    );
    started.push(box, here);
    cleanup.push(relay(clientPort, boxPort, source!));

    // The window's ssh reads this home's configuration and keys only.
    const dotSsh = join(here.home, ".ssh");
    mkdirSync(dotSsh, { mode: 0o700 });
    execFileSync("ssh-keygen", ["-q", "-t", "ed25519", "-N", PASSPHRASE, "-f", join(dotSsh, "id_test")]);
    const sshd = await startSshd(
      join(box.home, ".harness", "sshd"),
      box,
      readFileSync(join(dotSsh, "id_test.pub"), "utf8"),
    );
    cleanup.push(sshd.stop);
    writeFileSync(
      join(dotSsh, "config"),
      [
        "Host box",
        "  HostName 127.0.0.1",
        `  Port ${sshd.port}`,
        `  User ${userInfo().username}`,
        `  IdentityFile ${join(dotSsh, "id_test")}`,
        "  IdentitiesOnly yes",
        "  IdentityAgent none",
        // What a careless config would ask for; the window's ssh must refuse all of it.
        // The relay holds this port, so an ssh that tried the forward would say it cannot listen on it.
        `  LocalForward 127.0.0.1:${clientPort} 127.0.0.1:${boxPort}`,
        "  ForwardAgent yes",
        "  StrictHostKeyChecking no",
        "Host *.pattern",
        "  User nobody",
        "",
      ].join("\n"),
    );
    const project = join(here.home, "project");
    mkdirSync(project);
    seedIndex(here.home, [
      { id: "local", title: "Local work", cwd: project, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
    ]);
    const { page: app, quit } = await launch(here.home, { PATH: here.path, SSH_AUTH_SOCK: "" });
    const seen: JobEvent[] = [];
    const record = async () => {
      for (const job of await call<{ job: string }[]>(app, "environment_jobs"))
        for (const event of await call<JobEvent[]>(app, "environment_job_events", { job: job.job, after: 0 }))
          if (!seen.some((known) => known.job === event.job && known.seq === event.seq)) seen.push(event);
    };

    await openEnvironments(app);
    await expect(app.getByText(/^Checked /)).toBeVisible({ timeout: 30_000 });
    // The other computer is on the tailnet and has no listener yet.
    await expect(row(app, "localhost")).toContainText("Not accepting");
    await expect(row(app, "localhost")).toContainText("Found on tailnet");
    await expect(row(app, "mini")).toContainText("Offline");

    // Add it by its ssh alias: the dialog offers the hosts of this home's config, patterns left out.
    await app.getByRole("button", { name: "Add environment" }).click();
    const add = app.getByRole("dialog", { name: "Add environment" });
    await add.getByRole("tab", { name: "SSH" }).click();
    await expect(add.getByRole("list", { name: "Hosts in ~/.ssh/config" }).getByRole("button")).toHaveText(["box"]);
    await add.getByRole("list", { name: "Hosts in ~/.ssh/config" }).getByRole("button", { name: "box" }).click();
    await add.getByRole("button", { name: "Add and check" }).click();

    // Declining the unknown key ends the check: nothing ran on the host and no key was saved.
    const declined = await finishJob(app, "Check box", { trust: false });
    await record();
    expect(declined.ok).toBe(false);
    expect(declined.asked[0]).toContain("ED25519 key fingerprint is");
    expect(declined.asked[0]).toContain(`[127.0.0.1]:${sshd.port}`);
    expect(declined.message).toContain("Nothing was run there");
    expect(lines(join(sshd.dir, "commands"))).toEqual([]);
    expect(existsSync(join(dotSsh, "known_hosts"))).toBe(false);
    await expect(row(app, "box")).toContainText("Not checked");

    // Trusting it and unlocking the key lets the check read the host; it turns out to be `localhost` on the tailnet.
    await manage(app, "box", "Check");
    const checked = await finishJob(app, "Check box", { secret: PASSPHRASE });
    await record();
    expect(checked, checked.output + checked.message).toMatchObject({
      ok: true,
      asked: [expect.stringContaining("fingerprint"), "secret"],
    });
    expect(checked.message).toContain("it is localhost on your tailnet and is now listed under that name");
    expect(readFileSync(join(dotSsh, "known_hosts"), "utf8")).toContain(`[127.0.0.1]:${sshd.port} ssh-ed25519`);
    expect(lines(join(sshd.dir, "commands"))).toEqual(["sh"]);
    await expect(row(app, "box")).toHaveCount(0);
    const view = await call<View>(app, "environments_view");
    expect(view.hosts.find((host) => host.id === "localhost")).toMatchObject({
      kind: "tailnet",
      route: { kind: "ssh", target: "box" },
      facts: { os: "Darwin", service: expect.stringContaining("Not installed"), tailscale: "localhost" },
    });
    expect(lines(join(box.state, "launchctl.calls"))).toEqual([]);

    // Set it up: agent is there already, so the listener is installed, by the host's own CLI, inside its home.
    await manage(app, "localhost", "Set up…");
    const setUp = "Set up localhost as an environment";
    const effects = await confirmPlan(app, setUp);
    expect(effects.join("\n")).toContain("Connects to box with ssh");
    expect(effects.join("\n")).toContain("lets in only your own untagged devices");
    const installed = await finishJob(app, setUp, { secret: PASSPHRASE });
    await record();
    expect(installed, installed.output + installed.message).toMatchObject({ ok: true });
    expect(installed.asked.every((asked) => asked === "secret")).toBe(true);
    expect(installed.output).toContain("installing the listener");
    expect(alive(listenerPid(box))).toBe(true);
    expect(settings(box.home)).toMatchObject({ serve_tailnet: true, tailnet_port: boxPort });
    // This computer's own settings and startup were not touched by setting up the other one.
    expect(settings(here.home)).not.toHaveProperty("serve_tailnet");
    expect(lines(join(here.state, "launchctl.calls"))).toEqual([]);

    // Sessions reach it over the tailnet, where its listener asks Tailscale who connects; ssh carried none of it.
    await refresh(app);
    await expect(row(app, "localhost")).toContainText("Ready", { timeout: 30_000 });
    await expect(row(app, "localhost")).toContainText("No session runs there.");
    expect(lines(join(box.state, "tailscale.calls")).some((line) => line.startsWith(`whois --json ${source}`))).toBe(
      true,
    );
    expect(readFileSync(join(box.home, ".agents", "tailnet.log"), "utf8")).not.toContain("Refused");

    // Auto considers a remote host only after a session there has used this project.
    await call(app, "environment_default", { name: "auto" });
    const place = () =>
      call<{ name: string; considered: { name: string; skipped: string }[] }>(app, "environment_place", {
        cwd: project,
      });
    const weight = (weight: number) => call(app, "environment_weight", { id: "localhost", weight });
    await weight(100);
    const before = await place();
    expect(before.name).toBe("local");
    expect(before.considered).toContainEqual(
      expect.objectContaining({ name: "localhost", skipped: "has no session in this folder yet" }),
    );
    const journal = join(box.home, ".agents", "sessions");
    mkdirSync(journal, { recursive: true });
    writeFileSync(
      join(journal, "previous.jsonl"),
      [
        { type: "session", id: "previous", cwd: project },
        { type: "message", message: { role: "user", content: [{ type: "text", text: "Earlier work" }] } },
      ]
        .map((line) => JSON.stringify(line) + "\n")
        .join(""),
    );
    expect((await place()).name).toBe("localhost");
    for (const value of [50, 25, 0]) {
      await weight(value);
      expect((await place()).name).toBe("local");
    }
    await weight(50);
    // HOST-01: an active remote host is still eligible. Local wins ties only when the owner allows it.
    const remoteOnly = app.getByRole("switch", { name: "Remote only" });
    await remoteOnly.click();
    await expect(remoteOnly).toBeChecked();
    const remoteChoice = await place();
    expect(remoteChoice.name).toBe("localhost");
    expect(remoteChoice.considered.some((entry) => entry.name === "local")).toBe(false);
    await call(app, "environment_default", { name: "local" });

    // The command for a session there comes from Rust, and the picker offers the host.
    expect(await call<string[]>(app, "environment_launch", { id: "localhost" })).toEqual([
      "agent",
      "serve",
      "--on",
      "localhost",
    ]);
    await app.getByRole("region", { name: "Settings" }).getByRole("button", { name: "Done", exact: true }).click();
    const chat = app.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "local");
    await app.keyboard.press("ControlOrMeta+k");
    await app.keyboard.type("Start a session on another environment");
    await app.keyboard.press("Enter");
    const picker = app.getByRole("dialog", { name: "Start a session on" });
    await expect(picker.getByRole("button", { name: /localhost/ })).toContainText("Ready", { timeout: 30_000 });
    await expect(picker.getByRole("button", { name: /This computer/ })).toBeDisabled();
    await picker.getByRole("button", { name: /localhost/ }).click();
    await expect(picker).toHaveCount(0);
    await expect(chat).not.toHaveAttribute("data-thread", "local");
    const session = (await chat.getAttribute("data-thread"))!;
    const sessions = await call<{ id: string; command: string[]; project: string }[]>(app, "sessions");
    expect(sessions.find((row) => row.id === session)).toMatchObject({
      command: ["agent", "serve", "--on", "localhost"],
      project,
    });
    // A session with no conversation yet cannot move; the dialog says what to do instead of failing later.
    const handoff = await call<HandoffView>(app, "environment_handoff", { session });
    expect(handoff.source).toBe("localhost");
    expect(handoff.blocked).toContain("Send a message first");
    expect(handoff.targets).toEqual([expect.objectContaining({ name: "mini", online: false, blocked: "offline" })]);

    // Taking access back there: the listener stops and no longer starts, which the next refresh shows.
    await openEnvironments(app);
    await manage(app, "localhost", "Stop listener…");
    const stop = "Stop the listener on localhost";
    const stopEffects = await confirmPlan(app, stop, "Stop accepting");
    expect(stopEffects.join("\n")).toContain('Its "serve_tailnet" setting stays on');
    const stopped = await finishJob(app, stop, { secret: PASSPHRASE });
    await record();
    expect(stopped, stopped.output + stopped.message).toMatchObject({ ok: true });
    expect(alive(listenerPid(box))).toBe(false);
    expect(await answers(boxPort)).toBe(false);
    await refresh(app);
    await expect(row(app, "localhost")).toContainText("Not accepting");

    // A host that answers with another key than the saved one is not talked to at all.
    const ran = lines(join(sshd.dir, "commands")).length;
    await sshd.restart(true);
    await manage(app, "localhost", "Check");
    const changed = await finishJob(app, "Check localhost", { secret: PASSPHRASE });
    await record();
    expect(changed.ok).toBe(false);
    expect(changed.asked).toEqual([]);
    expect(changed.message).toContain("does not match the one saved for it");
    expect(lines(join(sshd.dir, "commands"))).toHaveLength(ran);

    // The secret reached ssh and nothing else: not an event, not a file of either home.
    expect(seen.length).toBeGreaterThan(10);
    expect(JSON.stringify(seen)).not.toContain(PASSPHRASE);
    for (const home of [here.home, box.home])
      for (const file of files(home)) expect(readFileSync(file).includes(PASSPHRASE), file).toBe(false);
    // ssh ran with forwarding off whatever the config asked: it never tried the port the config forwards.
    expect(JSON.stringify(seen)).not.toMatch(/forwarding|cannot listen|Address already in use/i);
    // And never with a weaker key check than the config's `no`: the unknown key was asked about, in the window.
    const prompts = seen.filter((event) => event.update.kind === "prompt");
    expect(prompts.some((event) => event.update.kind === "prompt" && event.update.confirm)).toBe(true);
    const verbs = new Set(lines(join(here.state, "tailscale.calls")).map((line) => line.split(" ")[0]));
    expect([...verbs].sort()).toEqual(["status", "whois"]);
    await delay(100);
    await quit();
  });
});

test("PKEY-17: /env keeps the current host, adds by name and forgets only on two deliberate D presses", async ({
  launch,
}) => {
  test.skip(!mac, "This test supplies macOS command substitutes");
  const here = machine(newHome(), "laptop", await freePort(), [{ name: "localhost" }], {
    environments: ["mini"],
    from_a_newer_agent: { kept: true },
  });
  const project = join(here.home, "project");
  mkdirSync(project);
  seedIndex(here.home, [{ id: "here", title: "Here", cwd: project, updated: 1, command: ["agent", "serve"] }]);
  const { page, quit } = await launch(here.home, { PATH: here.path });
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "here");
    const field = chat.getByRole("textbox", { name: "Message", exact: true });
    await field.fill("/env ");
    await field.press("Enter");
    const window = page.getByRole("dialog", { name: "Start a session on" });
    const local = window.getByRole("button", { name: /This computer/ });
    const add = window.getByRole("button", { name: "Add environment" });
    await expect(add).toBeEnabled({ timeout: 30000 });
    await expect(local).toBeFocused();
    await expect(local).toBeDisabled();
    await page.keyboard.press("Enter");
    await expect(window).toBeVisible();
    await expect(chat).toHaveAttribute("data-thread", "here");
    await page.keyboard.press("ArrowDown");
    const peer = window.getByRole("button", { name: /localhost/ });
    await expect(peer).toBeFocused();
    await page.keyboard.press("ArrowDown");
    const mini = window.getByRole("button", { name: /mini/ });
    await expect(mini).toBeFocused();
    await expect(mini).toBeDisabled();
    await page.keyboard.press("ArrowDown");
    await expect(add).toBeFocused();
    await page.keyboard.press("Enter");
    const name = window.getByRole("textbox", { name: "Tailscale name" });
    await expect(name).toBeFocused();
    await name.fill("cancelled");
    await page.keyboard.press("Escape");
    await expect(add).toBeVisible();
    expect(settings(here.home).environments).toEqual(["mini"]);
    await add.press("Enter");
    await name.fill("orchard");
    await name.press("Enter");
    const saved = window.getByRole("button", { name: /orchard/ });
    await expect(saved).toBeFocused();
    expect(settings(here.home).environments).toEqual(["mini", "orchard"]);
    await call(page, "environment_describe", { id: "orchard", label: "Apple grove", icon: "desktop" });
    await page.keyboard.press("d");
    const confirmation = window.getByRole("status").filter({ hasText: "Press D again to forget orchard" });
    await expect(confirmation).toBeVisible();
    await saved.dispatchEvent("keydown", { key: "d", code: "KeyD", repeat: true });
    await page.keyboard.press("ArrowUp");
    await expect(confirmation).toHaveCount(0);
    await page.keyboard.press("ArrowDown");
    await expect(saved).toBeFocused();
    await page.keyboard.press("d");
    await expect(confirmation).toBeVisible();
    expect(settings(here.home).environments).toEqual(["mini", "orchard"]);
    await page.keyboard.press("d");
    await expect.poll(() => settings(here.home).environments).toEqual(["mini"]);
    expect(settings(here.home).from_a_newer_agent).toEqual({ kept: true });
    const restored = await call<View>(page, "environment_save", { name: "orchard" });
    expect(restored.hosts.find((host) => host.id === "orchard")?.label).toBe("Apple grove");
    await expect(local).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(peer).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(window).toHaveCount(0);
    await expect(chat).not.toHaveAttribute("data-thread", "here");
    const sessions = await call<{ id: string; command: string[] }[]>(page, "sessions");
    const active = await chat.getAttribute("data-thread");
    expect(sessions.find((s) => s.id === active)?.command).toEqual(["agent", "serve", "--on", "localhost"]);
    // The simulated peer has no listener. Check the source stored for the new session.
    const handoff = await call<HandoffView>(page, "environment_handoff", { session: active });
    expect(handoff.source).toBe("localhost");
  } finally {
    await quit();
    reap(here);
  }
});

test("HOST-01: Remote only requires stopped listeners and never falls back to local", async ({ launch }) => {
  test.skip(!mac, "This test supplies macOS command substitutes");
  const home = newHome();
  const here = machine(home, "laptop", await freePort(), [{ name: "mini", online: false }], {
    environments: ["mini"],
    default_environment: "mini",
    from_newer_cli: true,
  });
  const written = settings(home);
  const { page, quit } = await launch(home, { PATH: here.path });
  expect((await call<View>(page, "environments_view")).remote_only).toBe(false);
  await call(page, "client_access_enable", { enabled: true });
  expect(await refused(page, "environment_remote_only", { enabled: true })).toContain("Turn off client access");
  await call(page, "client_access_enable", { enabled: false });
  await openEnvironments(page);
  const remote = page.getByRole("switch", { name: "Remote only" });
  await expect(remote).not.toBeChecked();
  await remote.click();
  await expect(remote).toBeChecked();
  expect(json(join(home, ".agents", "app", "environments.json")).remote_only).toBe(true);
  expect(await refused(page, "environment_launch", { id: "local" })).toContain("Remote only");
  expect(await refused(page, "environment_place", { cwd: home })).toContain("Remote only");
  expect(await refused(page, "start_in_worktree", { project: home, consent: null, prHead: null })).toContain(
    "Remote only",
  );
  expect(await refused(page, "start_session_on_branch", { source: "missing", branch: "main" })).toContain(
    "Remote only",
  );
  expect(await refused(page, "start_session", { command: [], cwd: home })).toContain("Remote only");
  expect(await refused(page, "environment_plan", { action: { kind: "service_install", id: "local" } })).toContain(
    "Remote only",
  );
  expect(await refused(page, "client_access_enable", { enabled: true })).toContain("Remote only");
  expect(await call(page, "environment_launch", { id: "mini" })).toEqual(["agent", "serve", "--on", "mini"]);
  await call(page, "environment_balancing", { enabled: true });
  expect(await refused(page, "environment_place", { cwd: home })).toContain("Remote only");
  await remote.click();
  await expect(remote).not.toBeChecked();
  expect(await call(page, "environment_launch", { id: "local" })).toEqual(["agent", "serve"]);
  // The host refresh also updates presence in environments.json. It must not restore a previous choice.
  for (const enabled of [true, false, true, false]) {
    await Promise.all([call(page, "environments_refresh"), call(page, "environment_remote_only", { enabled })]);
    expect((await call<View>(page, "environments_view")).remote_only).toBe(enabled);
    expect(json(join(home, ".agents", "app", "environments.json")).remote_only).toBe(enabled);
  }
  expect(settings(home)).toEqual(written);
  await quit();
});
