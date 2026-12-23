// A Linux computer reached over real ssh, set up from nothing: HOST-06 and HOST-07 through the packaged window.
//
// The other computer is a container (ssh-host/Dockerfile) with systemd and OpenSSH behind PAM. It asks for what a
// distribution's sshd asks for: a password, or a password and then a one-time code of pam_google_authenticator. The
// installer is this repository's `site/install.sh` and the binary it installs is a Linux build of `cli/`. Four things
// are stand-ins: Tailscale on both sides, the release server behind `curl`, the model, and the `uname` of the
// unsupported host.
//
// It needs Docker and that Linux build, so it runs on ask:
//   ADE_E2E_LINUX_AGENT=<path to a Linux agent> ADE_APP=... bunx playwright test ssh-host.e2e.ts
import { execFileSync } from "node:child_process";
import { createHmac, randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Page } from "@playwright/test";
import type { JobEvent } from "../src/environment-bindings";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import {
  LOGIN,
  OWNER,
  call,
  confirmPlan,
  files,
  finishJob,
  freePort,
  machine,
  manage,
  openEnvironments,
  reap,
  refresh,
  row,
  script,
  type Machine,
  type View,
} from "./environment-machines";
import { otherAddress } from "./machine-loopback";
import { submit } from "./serve-command-fixture";

const agent = process.env.ADE_E2E_LINUX_AGENT ?? "";
const NAME = `ade-e2e-ssh-host-${process.pid}`;
const IMAGE = "ade-e2e-ssh-host";
// Typed into the window. They must reach ssh and appear nowhere else.
const PASSWORD = `e2e-password-${randomBytes(6).toString("hex")}`;
const WRONG = `e2e-wrong-${randomBytes(6).toString("hex")}`;
const KEY = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

const docker = (args: string[], input?: string) =>
  execFileSync("docker", args, { encoding: "utf8", input, stdio: ["pipe", "pipe", "pipe"], timeout: 600_000 }).trim();
/** Runs `script` in the container as `user`. */
const on = (user: string, text: string) => docker(["exec", "-i", "-u", user, NAME, "sh"], `cd ~${user}\n${text}\n`);

/** The code an authenticator app shows for `KEY` now (RFC 6238). */
function code() {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  const bits = [...KEY].map((char) => alphabet.indexOf(char).toString(2).padStart(5, "0")).join("");
  const key = Buffer.from(bits.match(/.{8}/g)!.map((byte) => parseInt(byte, 2)));
  const step = Buffer.alloc(8);
  step.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000)));
  const hash = createHmac("sha1", key).update(step).digest();
  const at = hash[hash.length - 1]! & 15;
  return String((hash.readUInt32BE(at) & 0x7fffffff) % 1_000_000).padStart(6, "0");
}

let ssh = 0;
let port = 0;
let source: string | null = null;

test.describe("a Linux host over real ssh", () => {
  test.skip(!agent, "ADE_E2E_LINUX_AGENT names no Linux build of agent");

  test.beforeAll(async () => {
    test.setTimeout(600_000);
    source = await otherAddress();
    port = await freePort();
    docker(["build", "-q", "-t", IMAGE, resolve("e2e/ssh-host")]);
    docker(
      ["run", "-d", "--rm", "--name", NAME, "--privileged", "--tmpfs", "/run", "--tmpfs", "/run/lock"].concat(
        ["-p", "127.0.0.1::22", "-p", `127.0.0.1:${port}:24368`, "-v", `${resolve(agent)}:/release/agent:ro`],
        ["-v", `${resolve("../../site/install.sh")}:/release/install.sh:ro`, IMAGE],
      ),
    );
    ssh = Number(docker(["port", NAME, "22"]).split(":").pop());
    const status = {
      BackendState: "Running",
      // It is `localhost` on the tailnet of the test, where its published port answers.
      Self: { DNSName: "localhost.test-tailnet.ts.net.", UserID: OWNER, TailscaleIPs: ["ADDRESS"] },
      User: { [OWNER]: { LoginName: LOGIN } },
    };
    const whois = { Node: { Name: "laptop.test-tailnet.ts.net." }, UserProfile: { ID: OWNER, LoginName: LOGIN } };
    on(
      "root",
      `printf '%s\\n' 'orchard:${PASSWORD}' 'grove:${PASSWORD}' 'pear:${PASSWORD}' | chpasswd
echo '${JSON.stringify(status)}' | sed "s/ADDRESS/$(hostname -I | cut -d' ' -f1)/" > /etc/tailscale-status.json
echo '${JSON.stringify(whois)}' > /etc/tailscale-whois.json
printf '%s\\n" TOTP_AUTH\\n" WINDOW_SIZE 3\\n' ${KEY} > /home/grove/.google_authenticator
chown grove: /home/grove/.google_authenticator
chmod 400 /home/grove/.google_authenticator
mkdir -p /srv/site && echo 'Pears from the container' > /srv/site/index.html
chmod 755 /srv/site`,
    );
    docker(["exec", "-d", NAME, "python3", "-m", "http.server", "6789", "--bind", "127.0.0.1", "-d", "/srv/site"]);
    await expect
      .poll(() => docker(["exec", NAME, "sh", "-c", "systemctl is-active ssh.service || true"]), { timeout: 60_000 })
      .toBe("active");
  });

  test.afterAll(() => {
    if (agent) docker(["rm", "-f", NAME]);
  });

  /** This computer: a home whose ssh config knows the container, and nothing of the developer's keys. */
  function laptop(config: string[]): Machine {
    const here = machine(newHome(), "laptop", port, [{ name: "localhost", os: "linux" }], {}, source ?? "127.0.0.1");
    mkdirSync(join(here.home, ".ssh"), { mode: 0o700 });
    writeFileSync(
      join(here.home, ".ssh", "config"),
      [
        ...config,
        "Host *",
        "  HostName 127.0.0.1",
        `  Port ${ssh}`,
        "  IdentityAgent none",
        "  IdentityFile none",
        "",
      ].join("\n"),
    );
    return here;
  }

  async function add(app: Page, target: string) {
    await app.getByRole("button", { name: "Add environment" }).click();
    const dialog = app.getByRole("dialog", { name: "Add environment" });
    await dialog.getByRole("tab", { name: "SSH" }).click();
    await dialog.getByLabel("Host or SSH alias").fill(target);
    await dialog.getByRole("button", { name: "Add and check" }).click();
  }

  /** What every job said so far: no answer may be in it. */
  async function said(app: Page) {
    const events: JobEvent[] = [];
    for (const { job } of await call<{ job: string }[]>(app, "environment_jobs"))
      events.push(...(await call<JobEvent[]>(app, "environment_job_events", { job, after: 0 })));
    return JSON.stringify(events);
  }

  const clean = async (app: Page, here: Machine) => {
    const text = await said(app);
    for (const secret of [PASSWORD, WRONG]) {
      expect(text).not.toContain(secret);
      // The app renames its temporary files away while this reads.
      for (const file of files(here.home).filter((file) => !file.endsWith(".tmp")))
        expect(readFileSync(file).includes(secret), file).toBe(false);
    }
  };

  test("HOST-06, HOST-07: a host with nothing on it is signed in to with a password, set up, used and stopped", async ({
    launch,
  }) => {
    test.setTimeout(300_000);
    // A command of the alias's own would take the script's place, and a forward would open a port here.
    const here = laptop([
      "Host 127.0.0.1",
      "  RemoteCommand echo hijacked",
      `  LocalForward ${await freePort()} 127.0.0.1:22`,
    ]);
    const target = "orchard@127.0.0.1";
    const project = join(here.home, "project");
    mkdirSync(project);
    seedIndex(here.home, [{ id: "local", title: "Local work", cwd: project, updated: 1, command: [] }]);
    const { page, quit } = await launch(here.home, { PATH: here.path, SSH_AUTH_SOCK: "" });
    await openEnvironments(page);
    await expect(page.getByText(/^Checked /)).toBeVisible({ timeout: 30_000 });
    await expect(row(page, "localhost")).toContainText("Not accepting");

    // The same wrong password twice is ssh's limit: nothing ran there, and the window says what to do.
    await add(page, target);
    const wrong = await finishJob(page, `Check ${target}`, { secret: () => WRONG });
    expect(wrong.ok).toBe(false);
    expect(wrong.asked).toEqual([
      expect.stringContaining("fingerprint"),
      `${target}'s password:`,
      `${target}'s password:`,
    ]);
    expect(wrong.message).toContain("The host refused the sign-in. Nothing was run there.");
    await expect(row(page, target)).toContainText("Not checked");

    // Declining sends no guess at all.
    await manage(page, target, "Check");
    const declined = await finishJob(page, `Check ${target}`, { secret: () => null });
    expect(declined).toMatchObject({ ok: false, asked: [`${target}'s password:`] });
    expect(declined.message).toContain("You declined to sign in. Nothing was run there.");
    expect(on("root", "journalctl -u ssh --no-pager | grep -c 'Failed password for orchard'")).toBe("2");

    // One mistake, then the right one.
    await manage(page, target, "Check");
    const answers = [WRONG, PASSWORD];
    const checked = await finishJob(page, `Check ${target}`, { secret: () => answers.shift()! });
    expect(checked, checked.output + checked.message).toMatchObject({ ok: true });
    expect(checked.asked).toHaveLength(2);
    expect(checked.message).toMatch(/^Linux (aarch64|x86_64); agent is not installed; no listener; it is localhost on/);
    expect(checked.output).not.toMatch(/hijacked|forward/i);
    // The check changed nothing there.
    expect(on("orchard", "ls -A | grep -v -E '^\\.(bash|profile|cache)' || true")).toBe("");

    await manage(page, "localhost", "Set up…");
    const setUp = "Set up localhost as an environment";
    expect((await confirmPlan(page, setUp)).join("\n")).toContain("https://agent.rokartur.com/install.sh");
    const installed = await finishJob(page, setUp, { secret: () => PASSWORD });
    expect(installed, installed.output + installed.message).toMatchObject({ ok: true });
    expect(installed.output).toContain("Installing agent...");
    expect(installed.output).toMatch(/Installed agent \S+ to \/home\/orchard\/\.local\/bin\/agent/);
    // The release's file came through the installer, checked against its sum, and systemd runs the listener for good.
    expect(on("orchard", "cat curl.calls").split("\n")[0]).toBe("-fsSL https://agent.rokartur.com/install.sh");
    const unit = "XDG_RUNTIME_DIR=/run/user/$(id -u) systemctl --user";
    expect(on("orchard", `${unit} is-active agent-tailnet.service; ${unit} is-enabled agent-tailnet.service`)).toBe(
      "active\nenabled",
    );
    expect(on("orchard", "ls /var/lib/systemd/linger")).toContain("orchard");

    // The owner of that computer signs in to a model there.
    docker(["exec", "-d", NAME, "python3", "/opt/model.py"]);
    const model = { id: "first", context_window: 200000, max_tokens: 8192 };
    const provider = { name: "fixture", base_url: "http://127.0.0.1:6791", api: "anthropic", models: [model] };
    const hostSettings = JSON.parse(on("orchard", "cat .agents/settings.json")) as object;
    const signedIn = {
      model: "fixture/first",
      small_model: "fixture/first",
      custom_providers: [provider],
      trusted_projects: [project],
    };
    on("orchard", `cat > .agents/settings.json <<'E'\n${JSON.stringify({ ...hostSettings, ...signedIn })}\nE`);

    // Sessions reach it past ssh, on the port the test's tailnet gives it.
    await refresh(page);
    await expect(row(page, "localhost")).toContainText("Ready", { timeout: 30_000 });
    await page.getByRole("region", { name: "Settings" }).getByRole("button", { name: "Done", exact: true }).click();
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "local");
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("Start a session on another environment");
    await page.keyboard.press("Enter");
    const picker = page.getByRole("dialog", { name: "Start a session on" });
    await expect(picker.getByRole("button", { name: /localhost/ })).toContainText("Ready", { timeout: 30_000 });
    await picker.getByRole("button", { name: /localhost/ }).click();
    await expect(picker).toHaveCount(0);
    await expect(chat).not.toHaveAttribute("data-thread", "local");
    // A session runs in the same folder there. Without it the thread says so, and goes on once it is there.
    await expect(chat).toContainText(`${project} is not on localhost.`, { timeout: 60_000 });
    on("root", `mkdir -p '${project}' && chown orchard: '${project}'`);
    await chat.getByRole("button", { name: "Reconnect" }).click();
    await expect(chat.getByRole("button", { name: "Reconnect" })).toHaveCount(0, { timeout: 60_000 });
    await submit(page, "Are the pears ripe?");
    await expect.poll(() => chat.innerText(), { timeout: 60_000 }).toContain("Pears are ripe on the host.");
    expect(on("orchard", "pgrep -u orchard -f 'agent serve' | wc -l")).toBe("2");

    // Stopped over ssh, it takes no more sessions; the one that runs goes on.
    await openEnvironments(page);
    await manage(page, "localhost", "Stop listener…");
    const stop = "Stop the listener on localhost";
    await confirmPlan(page, stop, "Stop accepting");
    const stopped = await finishJob(page, stop, { secret: () => PASSWORD });
    expect(stopped, stopped.output + stopped.message).toMatchObject({ ok: true });
    expect(on("orchard", "pgrep -u orchard -f 'agent serve' | wc -l")).toBe("1");
    await refresh(page);
    await expect(row(page, "localhost")).toContainText("Not accepting");
    // Forgotten, no route leads there any more. The computer itself is still on the tailnet.
    await manage(page, "localhost", "Forget");
    await expect
      .poll(
        async () => (await call<View>(page, "environments_view")).hosts.find((host) => host.id === "localhost")?.route,
      )
      .toBeNull();
    await clean(page, here);
    await quit();
    reap(here);
  });

  test("HOST-07: a host that also wants a code asks in the window, once when the user keeps a ControlMaster", async ({
    launch,
  }) => {
    test.setTimeout(240_000);
    // A socket's path fits 104 bytes on macOS, less than this home's own path leaves.
    const sockets = mkdtempSync("/tmp/ade-e2e-cm-");
    const here = laptop([
      "Host grove",
      "  User grove",
      `  ControlPath ${sockets}/c-%C`,
      "Host kept",
      "  User grove",
      "  ControlMaster auto",
      "  ControlPersist 60",
      `  ControlPath ${sockets}/k-%C`,
    ]);
    const config = join(here.home, ".ssh", "config");
    seedIndex(here.home, [
      { id: "far", title: "Far", cwd: here.home, updated: 1, command: ["agent", "serve", "--on", "localhost"] },
    ]);
    const { page, quit } = await launch(here.home, { PATH: here.path, SSH_AUTH_SOCK: "" });
    await openEnvironments(page);
    await expect(page.getByText(/^Checked /)).toBeVisible({ timeout: 30_000 });
    const reply = (question: string) => (/verification code/i.test(question) ? code() : PASSWORD);
    const both = [expect.stringMatching(/Password:$/), expect.stringMatching(/Verification code:$/)];

    // The password was right and the code was not given: that is no sign-in.
    await add(page, "grove");
    const declined = await finishJob(page, "Check grove", {
      secret: (question) => (/verification code/i.test(question) ? null : PASSWORD),
    });
    expect(declined, declined.output + declined.message).toMatchObject({
      ok: false,
      asked: [expect.stringContaining("fingerprint"), ...both],
    });
    expect(declined.message).toContain("You declined to sign in. Nothing was run there.");

    // A wrong code fails the pair, and ssh asks for both again.
    await manage(page, "grove", "Check");
    const codes = ["000000"];
    const retried = await finishJob(page, "Check grove", {
      secret: (question) => (/verification code/i.test(question) ? (codes.pop() ?? code()) : PASSWORD),
    });
    expect(retried, retried.output + retried.message).toMatchObject({ ok: true });
    expect(retried.asked).toEqual([...both, ...both]);
    await expect(row(page, "localhost")).toBeVisible();

    // A forwarded port has no window to ask in: the page says why it is empty and how to sign in.
    const forward = async (action: string, at?: number) =>
      (await invoke(page, "browser_forward", { id: "far", action, port: at })) as { items: { local: number }[] };
    const { items } = await forward("start", 6789);
    const local = `http://127.0.0.1:${items[0]!.local}/`;
    const shut = await fetch(local);
    expect(shut.status).toBe(502);
    expect(await shut.text()).toContain("A forwarded port cannot ask for a password or a code.");

    // The user signs in once in a terminal, as for any host with a second factor.
    const answer = join(here.home, "answer");
    script(answer, `#!/bin/sh\ncase "$1" in *erification*) echo ${code()} ;; *) echo ${PASSWORD} ;; esac\n`);
    const known = join(here.home, ".ssh", "known_hosts");
    const terminal = (args: string[]) =>
      execFileSync("ssh", ["-F", config, "-o", `UserKnownHostsFile=${known}`, ...args], {
        env: {
          PATH: process.env.PATH,
          HOME: here.home,
          SSH_ASKPASS: answer,
          SSH_ASKPASS_REQUIRE: "force",
          DISPLAY: ":0",
        },
        stdio: "pipe",
      });
    terminal(["-M", "-N", "-f", "grove"]);
    writeFileSync(answer, "");
    expect(await (await fetch(local)).text()).toBe("Pears from the container\n");
    await manage(page, "localhost", "Check");
    const shared = await finishJob(page, "Check localhost", { secret: () => null });
    expect(shared, shared.message).toMatchObject({ ok: true, asked: [] });
    // A port nothing listens on is its own answer.
    const { items: more } = await forward("start", 6790);
    const dead = await fetch(`http://127.0.0.1:${more[1]!.local}/`);
    expect([dead.status, await dead.text()]).toEqual([
      502,
      "Nothing answers on port 6790 of grove. Start the server there, then reload.",
    ]);

    // Signed out in the terminal, the window asks again and the port is shut again.
    terminal(["-O", "exit", "grove"]);
    await expect.poll(async () => (await fetch(local)).status).toBe(502);
    await manage(page, "localhost", "Check");
    const again = await finishJob(page, "Check localhost", { secret: reply });
    expect(again, again.message).toMatchObject({ ok: true, asked: both });

    // A config that keeps the connection by itself: the job that made it ends all the same, and the next asks nothing.
    await manage(page, "localhost", "Forget");
    await add(page, "kept");
    const first = await finishJob(page, "Check kept", { secret: reply });
    expect(first, first.message).toMatchObject({ ok: true, asked: both });
    await manage(page, "localhost", "Check");
    const second = await finishJob(page, "Check localhost", { secret: () => null });
    expect(second, second.message).toMatchObject({ ok: true, asked: [] });
    terminal(["-O", "exit", "kept"]);
    rmSync(sockets, { recursive: true, force: true });
    await clean(page, here);
    await quit();
    reap(here);
  });

  test("HOST-06: a system without a release is named by the check and refused before anything is downloaded", async ({
    launch,
  }) => {
    test.setTimeout(120_000);
    const here = laptop(["Host pear", "  User pear"]);
    seedIndex(here.home, [{ id: "a", title: "A", cwd: here.home, updated: 1, command: [] }]);
    const { page, quit } = await launch(here.home, { PATH: here.path, SSH_AUTH_SOCK: "" });
    // The tailnet name would list it under the name of the other two; this one has no Tailscale.
    on("root", "mv /etc/tailscale-status.json /etc/tailscale-status.kept");
    try {
      await openEnvironments(page);
      await expect(page.getByText(/^Checked /)).toBeVisible({ timeout: 30_000 });
      await add(page, "pear");
      const checked = await finishJob(page, "Check pear", { secret: () => PASSWORD });
      expect(checked, checked.output + checked.message).toMatchObject({ ok: true });
      expect(checked.message).toBe(
        "Linux riscv64: agent has no release for this system, so it cannot be set up. Choose macOS or Linux on arm64 or x86_64.",
      );
      await expect(row(page, "pear")).toContainText("Unsupported system");
      await manage(page, "pear", "Set up…");
      const setUp = "Set up pear as an environment";
      await confirmPlan(page, setUp);
      const tried = await finishJob(page, setUp, { secret: () => PASSWORD });
      expect(tried.ok).toBe(false);
      expect(tried.message).toContain(
        "Unsupported Agent host (Linux riscv64). Choose macOS or Linux on arm64 or x86_64. Nothing was downloaded.",
      );
      expect(on("pear", "ls -A | grep -v -E '^\\.(bash|profile|cache)' || true")).toBe("");
      await clean(page, here);
    } finally {
      on("root", "mv /etc/tailscale-status.kept /etc/tailscale-status.json");
    }
    await quit();
    reap(here);
  });
});
