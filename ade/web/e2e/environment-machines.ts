// The computers of the environment tests: homes on this machine that a real sshd reaches and a simulated launchd serves.
// environments.e2e.ts says what is simulated and what is real.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { userInfo } from "node:os";
import { join, resolve } from "node:path";
import type { Page } from "@playwright/test";
import type { EnvironmentsView_Serialize } from "../src/environment-bindings";
import { expect, invoke } from "./app";

export type View = EnvironmentsView_Serialize;

export const mac = process.platform === "darwin";
export const cli = resolve(process.env.ADE_AGENT_CLI || "../../cli/target/debug/agent");
export const SSHD = "/usr/sbin/sshd";
export const SYSTEM_PATH = "/usr/bin:/bin:/usr/sbin:/sbin";
export const LABEL = "com.rokartur.agent.tailnet";
export const OWNER = 7;
export const LOGIN = "tester@example.com";
// The secret the test types into the window. It must reach ssh and appear nowhere else.
export const PASSPHRASE = `e2e-secret-${process.pid}-${Date.now()}`;

export const call = <T>(app: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(app, command, args) as Promise<T>;
export async function openEnvironments(app: Page) {
  const pages = app.getByRole("navigation", { name: "Settings pages" });
  // A page that was only just loaded may not listen for its keys yet.
  await expect(async () => {
    await app.keyboard.press("ControlOrMeta+Comma");
    await expect(pages).toBeVisible({ timeout: 3000 });
  }).toPass();
  const button = pages.getByRole("button", { name: "Environments", exact: true });
  await button.click();
  await expect(button).toHaveAttribute("aria-current", "page");
}

export const refused = (app: Page, command: string, args: Record<string, unknown> = {}) =>
  call(app, command, args).then(
    () => "",
    (error: unknown) => String(error instanceof Error ? error.message : error),
  );
export const json = (path: string) => JSON.parse(readFileSync(path, "utf8")) as Record<string, unknown>;
export const settings = (home: string) => json(join(home, ".agents", "settings.json"));
export const lines = (path: string) => (existsSync(path) ? readFileSync(path, "utf8").split("\n").filter(Boolean) : []);

export function script(path: string, text: string) {
  writeFileSync(path, text);
  chmodSync(path, 0o755);
}

export function freePort() {
  return new Promise<number>((done, failed) => {
    const probe = createServer();
    probe.once("error", failed);
    probe.listen(0, "127.0.0.1", () => {
      const address = probe.address();
      probe.close(() => done(typeof address === "object" && address ? address.port : 0));
    });
  });
}

export function answers(port: number, host = "127.0.0.1") {
  return new Promise<boolean>((done) => {
    const socket = connect({ port, host });
    socket.setTimeout(500, () => done(false));
    socket.once("connect", () => done(true)).once("error", () => done(false));
    socket.once("close", () => socket.destroy());
  });
}

export type Peer = { name: string; os?: string; online?: boolean; user?: number; tags?: string[] };

export function tailscaleStatus(self: string, address: string, peers: Peer[]) {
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

export type Machine = { home: string; state: string; bin: string; path: string; port: number };

/** A computer of the test: a home with the CLI's settings, and a PATH whose `agent`, `tailscale` and `launchctl` stay inside it. */
export function machine(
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
while [ -f "$S/tailscale.hold" ]; do sleep 0.1; done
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

export const listenerPid = (computer: Machine) => {
  const file = join(computer.state, "launchd", `${LABEL}.pid`);
  return existsSync(file) ? Number(readFileSync(file, "utf8")) : 0;
};
export const alive = (pid: number) => {
  if (!pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

/** Ends what the test's launchd started, should a test fail before it stops it. */
export function reap(computer: Machine) {
  const pid = listenerPid(computer);
  if (alive(pid)) process.kill(pid, "SIGKILL");
}

/** The developer's own listener, which no test may touch: its pid, or what launchctl says when there is none. */
export function realListener() {
  try {
    const printed = execFileSync("/bin/launchctl", ["print", `gui/${userInfo().uid}/${LABEL}`], { encoding: "utf8" });
    return /^\s*pid = (\d+)/m.exec(printed)?.[1] ?? "loaded, not running";
  } catch {
    return "not loaded";
  }
}

export type Sshd = { port: number; dir: string; restart: (newKey: boolean) => Promise<void>; stop: () => void };

/** An `sshd` of the test on 127.0.0.1: one authorized key, no forwarding, every command run inside `box`. */
export async function startSshd(dir: string, box: Machine, publicKey: string): Promise<Sshd> {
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
export async function confirmPlan(app: Page, title: string, button = "Continue") {
  const dialog = app.getByRole("dialog", { name: title });
  await expect(dialog.getByRole("list", { name: "What this does" }).getByRole("listitem").first()).toBeVisible();
  const effects = await dialog.getByRole("list", { name: "What this does" }).getByRole("listitem").allTextContents();
  await dialog.getByRole("button", { name: button, exact: true }).click();
  return effects;
}

/** Answers what `ssh` asks in the job's dialog until the job ends; resolves with its last line. `secret` as a function
 *  gets each question's words and declines it with null. */
export async function finishJob(
  app: Page,
  title: string,
  answer: { trust?: boolean; secret?: string | ((question: string) => string | null) } = {},
) {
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
      asked.push(await dialog.getByRole("region", { name: "Question from ssh" }).locator(".ssh-asks").innerText());
      await (answer.trust === false ? decline : trust).click();
      await expect(trust).toBeHidden();
    } else {
      expect(await secret.getAttribute("type")).toBe("password");
      await expect(secret).toHaveValue("");
      let reply: string | null = null;
      if (typeof answer.secret === "function") {
        const question = (await secret.getAttribute("aria-label"))!.trim();
        asked.push(question);
        reply = answer.secret(question);
      } else {
        asked.push("secret");
        reply = answer.secret ?? "";
      }
      const prompt = dialog.getByRole("region", { name: "Question from ssh" });
      const answered = dialog.locator(`[data-prompt="${await prompt.getAttribute("data-prompt")}"]`);
      if (reply === null) await decline.click();
      else {
        await secret.fill(reply);
        await dialog.getByRole("button", { name: "Send", exact: true }).click();
      }
      // The next question may be there before this one was seen to go.
      await expect(answered).toHaveCount(0);
    }
  }
  const ok = (await dialog.getByRole("alert").count()) === 0;
  const message = await dialog.locator('[role="status"], [role="alert"]').last().innerText();
  const output = await dialog.getByRole("log", { name: "Output" }).innerText();
  await done.click();
  await expect(dialog).toBeHidden();
  return { ok, message, output, asked };
}

export const row = (app: Page, label: string) =>
  app.getByRole("list", { name: "Environments" }).getByRole("listitem", { name: label, exact: true });

export async function manage(app: Page, label: string, button: string) {
  const toggle = row(app, label).getByRole("button", { name: `Manage ${label}` });
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await row(app, label).getByRole("button", { name: button, exact: true }).click();
}

export async function refresh(app: Page) {
  await app.getByRole("button", { name: "Refresh", exact: true }).click();
  await expect(app.getByRole("button", { name: "Refresh", exact: true })).toBeEnabled({ timeout: 30_000 });
  await expect(app.getByText(/^Checked /)).toBeVisible();
}

/** Every file under `dir`, for a search of what was written. */
export function files(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    return entry.isDirectory() ? files(path) : entry.isFile() ? [path] : [];
  });
}
