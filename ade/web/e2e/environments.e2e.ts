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
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { userInfo } from "node:os";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";
import {
  PASSPHRASE,
  call,
  openEnvironments,
  freePort,
  answers,
  confirmPlan,
  finishJob,
  row,
  manage,
  files,
  type View,
} from "./environment-machines";

for (const [variable, title] of [
  ["ADE_TEST_WSL", "HOST-08: a WSL distribution is listed, checked and set up by scripts that run inside it"],
  ["ADE_TEST_WSL2", "HOST-08: a WSL 2 distribution is added by its button, checked and set up"],
] as const)
  test(title, async ({ launch }) => {
    const distro = process.env[variable] ?? "";
    test.skip(process.platform !== "win32" || !distro, `needs Windows with a WSL distribution named in ${variable}`);
    test.setTimeout(240_000);
    const inside = (line: string) =>
      execFileSync("wsl.exe", ["--distribution", distro, "--exec", "sh", "-c", line], { encoding: "utf8" });
    // The agent of the distribution is a stand-in, which writes down what it was asked.
    const stand = `#!/bin/sh
echo "$*" >> "$HOME/agent.calls"
case "$*" in
  --version) echo "agent 9.9.9" ;;
  --help) echo "agent service install" ;;
  "service install") echo "Installed by the stand-in." ;;
  "service status") echo "Running, pid 7." ;;
esac
`;
    const encoded = Buffer.from(stand).toString("base64");
    inside(
      `mkdir -p "$HOME/.local/bin" && echo ${encoded} | base64 -d > "$HOME/.local/bin/agent" && chmod +x "$HOME/.local/bin/agent" && rm -f "$HOME/agent.calls"`,
    );
    try {
      // Someone who set it reads the same list.
      const { page, quit } = await launch(newHome(), { WSL_UTF8: "1" });
      await openEnvironments(page);
      await page.getByRole("button", { name: "Add environment" }).click();
      const add = page.getByRole("dialog", { name: "Add environment" });
      await add.getByRole("tab", { name: "WSL" }).click();
      const entry = add
        .getByRole("list", { name: "WSL distributions" })
        .getByRole("listitem")
        .filter({ hasText: new RegExp(`^${distro}\\s*WSL`) });
      await expect(entry).toContainText(
        variable === "ADE_TEST_WSL" ? /WSL [12] · (Running|Stopped) · default/ : /WSL 2 · /,
        {
          timeout: 60_000,
        },
      );
      const button = entry.getByRole("button", { name: "Add and check" });
      // The runner's default distribution is of WSL 1, which the dialog refuses for want of systemd; a script runs in both.
      if ((await entry.textContent())!.includes("WSL 1 ")) {
        await expect(button).toBeDisabled();
        await expect(button).toHaveAttribute("title", "Tailscale and systemd need WSL 2.");
        await page.keyboard.press("Escape");
        await call<View>(page, "environment_add_route", { route: { kind: "wsl", distro }, label: "" });
        await page.reload();
        await openEnvironments(page);
        await manage(page, distro, "Check");
      } else await button.click();
      const checked = await finishJob(page, `Check ${distro}`);
      expect(checked, checked.output + checked.message).toMatchObject({ ok: true });
      expect(checked.message).toContain("Linux x86_64; agent 9.9.9; listener: Running, pid 7");
      const host = (await call<View>(page, "environments_view")).hosts.find((each) => each.id === `wsl:${distro}`);
      expect(host).toMatchObject({ kind: "wsl", route: { kind: "wsl", distro }, facts: { os: "Linux" } });

      await manage(page, distro, "Set up…");
      const setUp = `Set up ${distro} as an environment`;
      const effects = await confirmPlan(page, setUp);
      expect(effects.join("\n")).toContain(`Runs in the WSL distribution ${distro} on this computer.`);
      const installed = await finishJob(page, setUp);
      expect(installed, installed.output + installed.message).toMatchObject({ ok: true });
      expect(installed.output).toContain("Installed by the stand-in.");
      expect(inside(`cat "$HOME/agent.calls"`).split("\n")).toContain("service install");
      await quit();
    } finally {
      inside(`rm -f "$HOME/.local/bin/agent" "$HOME/agent.calls"`);
    }
  });

test("HOST-07: on Windows the window answers its ssh, and HOST-06: a system without a release is named by the check", async ({
  launch,
}) => {
  test.skip(process.platform !== "win32", "Windows' own ssh and sshd; the tailnet tests above cover the others");
  const openssh = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "OpenSSH");
  const sshd = join(openssh, "sshd.exe");
  // Windows Server 2025 has it. A runner without it must not pass for one that was tested.
  test.skip(!existsSync(sshd) && !process.env.CI, "no sshd to start for the test");
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const dotSsh = join(home, ".ssh");
  mkdirSync(dotSsh);
  const keygen = (file: string, passphrase: string) =>
    execFileSync(join(openssh, "ssh-keygen.exe"), ["-q", "-t", "ed25519", "-N", passphrase, "-f", file]);
  keygen(join(dotSsh, "id_test"), PASSPHRASE);
  keygen(join(home, "host_key"), "");
  const port = await freePort();
  const slashes = (path: string) => path.replaceAll("\\", "/");
  writeFileSync(
    join(home, "sshd_config"),
    [
      `Port ${port}`,
      "ListenAddress 127.0.0.1",
      `HostKey ${slashes(join(home, "host_key"))}`,
      `PidFile ${slashes(join(home, "sshd.pid"))}`,
      `AuthorizedKeysFile ${slashes(join(dotSsh, "id_test.pub"))}`,
      "StrictModes no",
      "PasswordAuthentication no",
      "",
    ].join("\n"),
  );
  writeFileSync(
    join(dotSsh, "config"),
    `Host box\n  HostName 127.0.0.1\n  Port ${port}\n  User ${userInfo().username}\n  IdentityFile ${slashes(join(dotSsh, "id_test"))}\n  IdentitiesOnly yes\n  IdentityAgent none\n`,
  );
  const server = spawn(sshd, ["-D", "-e", "-f", join(home, "sshd_config")], { stdio: ["ignore", "ignore", "pipe"] });
  let log = "";
  server.stderr.on("data", (chunk) => (log += chunk));
  try {
    await expect.poll(() => answers(port), { message: "the test's sshd listens" }).toBe(true);
    const { page: app, quit } = await launch(home, { PATH: `${openssh};${process.env.PATH}`, SSH_AUTH_SOCK: "" });
    await openEnvironments(app);
    await app.getByRole("button", { name: "Add environment" }).click();
    const add = app.getByRole("dialog", { name: "Add environment" });
    await add.getByRole("tab", { name: "SSH" }).click();
    await add.getByRole("list", { name: "Hosts in ~/.ssh/config" }).getByRole("button", { name: "box" }).click();
    await add.getByRole("button", { name: "Add and check" }).click();
    const declined = await finishJob(app, "Check box", { trust: false });
    expect(declined.asked[0], declined.message + log).toContain("ED25519 key fingerprint is");
    expect(declined.message).toContain("Nothing was run there");
    expect(existsSync(join(dotSsh, "known_hosts"))).toBe(false);

    await manage(app, "box", "Check");
    const checked = await finishJob(app, "Check box", { secret: PASSPHRASE });
    expect(checked.asked, checked.message + log).toEqual([expect.stringContaining("fingerprint"), "secret"]);
    // The host is this computer, whose `sh` is Git's: Agent has no installer for it.
    expect(checked.output + checked.message, log).toContain("agent has no release for this system");
    await expect(row(app, "box")).toContainText("Unsupported system");
    await quit();
  } finally {
    server.kill();
  }
  for (const file of files(join(home, ".agents"))) expect(readFileSync(file).includes(PASSPHRASE), file).toBe(false);
});
