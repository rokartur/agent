// Computers with an agent CLI of their own to update: each is a home on this machine behind a test sshd
// (environment-machines.ts) that runs a copy of the built CLI. Their releases come from a loopback server, which only a
// debug build of the CLI asks (AGENT_TEST_RELEASES), and the newer release is that same build with its version changed.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { tmpdir, userInfo } from "node:os";
import { join } from "node:path";
import { newHome } from "./app";
import { cli, freePort, listenerPid, machine, reap, script, startSshd, type Machine } from "./environment-machines";

const ASSET = `agent-${process.platform === "darwin" ? "macos" : process.platform}-${process.arch === "arm64" ? "aarch64" : "x86_64"}`;

const cleanup: (() => void)[] = [];
export function stopHosts() {
  for (const stop of cleanup.splice(0)) stop();
}

const versionOf = (program: string, env: Record<string, string> = {}) =>
  execFileSync(program, ["--version"], { env: { PATH: "/usr/bin:/bin", ...env } })
    .toString()
    .trim()
    .replace(/^agent /, "");

/** The release above the built CLI: its first number, the same length, so it fits in the binary. */
export const nextCli = () => versionOf(cli, { HOME: tmpdir() }).replace(/^\d+/, (first) => "9".repeat(first.length));

/** What `agent --version` says on `computer`. */
export const installedCli = (computer: Machine) =>
  versionOf(join(computer.bin, "agent"), { HOME: computer.home, PATH: computer.path });

/** Computers by name: `broken` get a SHA-256 that is not their download's, `refused` no answer about releases, and the
 * downloads of the `held` wait until they leave it. */
export type CliReleases = { url: string; broken: Set<string>; refused: Set<string>; held: Set<string> };

/** Serves one newer release to each computer under a path of its own. */
export async function cliReleases(): Promise<CliReleases> {
  const dir = mkdtempSync(join(tmpdir(), "ade-t3-cli-release-"));
  cleanup.push(() => rmSync(dir, { recursive: true, force: true }));
  const next = nextCli();
  const bytes = readFileSync(cli);
  const current = versionOf(cli, { HOME: dir });
  for (let at = bytes.indexOf(current); at >= 0; at = bytes.indexOf(current, at + current.length))
    bytes.write(next, at);
  const file = join(dir, ASSET);
  writeFileSync(file, bytes, { mode: 0o755 });
  // The change broke the ad hoc signature, and macOS ends a program whose signature is broken.
  if (process.platform === "darwin") execFileSync("codesign", ["--force", "--sign", "-", file]);
  const release = readFileSync(file);
  const digest = createHash("sha256").update(release).digest("hex");
  const [broken, refused, held] = [new Set<string>(), new Set<string>(), new Set<string>()];
  const server: Server = createServer(async (request, response) => {
    const [, name = "", , ...rest] = (request.url ?? "").split("/");
    const path = rest.join("/");
    while (path === `download/v${next}/${ASSET}` && held.has(name)) await new Promise((later) => setTimeout(later, 50));
    if ((path === "latest" || path === "tags.json") && refused.has(name)) response.writeHead(403).end();
    // A CLI that is a pre-release itself asks here.
    else if (path === "tags.json") response.end(JSON.stringify([{ ref: `refs/tags/v${next}` }]));
    else if (path === "latest") response.writeHead(302, { location: `/${name}/releases/tag/v${next}` }).end();
    else if (path === `tag/v${next}`) response.end();
    else if (path === `download/v${next}/${ASSET}`) response.end(release);
    else if (path === `download/v${next}/SHA256SUMS`)
      response.end(`${broken.has(name) ? "0".repeat(64) : digest}  ${ASSET}\n`);
    else response.writeHead(404).end();
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  cleanup.push(() => server.close());
  const address = server.address();
  if (typeof address !== "object" || !address) throw new Error("the release server has no port");
  return { url: `http://127.0.0.1:${address.port}`, broken, refused, held };
}

/** Gives `computer` its own copy of the built CLI, asking `releases` as `name`. */
function ownCli(computer: Machine, name: string, releases: CliReleases) {
  const dir = join(computer.state, "cli");
  const program = join(dir, "agent");
  mkdirSync(dir, { recursive: true });
  const install = () => {
    rmSync(program, { force: true });
    copyFileSync(cli, program);
  };
  install();
  script(
    join(computer.bin, "agent"),
    `#!/bin/sh
echo "$*" >> '${computer.state}/agent.calls'
PATH='${computer.bin}':$PATH
AGENT_TEST_RELEASES='${releases.url}/${name}/releases'
export PATH AGENT_TEST_RELEASES
exec '${program}' "$@"
`,
  );
  return install;
}

export type Host = Machine & { reinstall: () => void; listener: () => number };

/** This computer, and one per name that its `~/.ssh/config` reaches by that name with a key of the test's, which
 * `passphrase` locks. The simulated tailnet lists each as `<name>-tailnet`, which a check learns. */
export async function startHosts(
  names: string[],
  releases: CliReleases,
  passphrase = "",
): Promise<{ here: Machine; hosts: Host[] }> {
  const here = machine(
    newHome(),
    "laptop",
    await freePort(),
    names.map((name) => ({ name: `${name}-tailnet` })),
  );
  cleanup.push(() => reap(here));
  ownCli(here, "here", releases);
  const dotSsh = join(here.home, ".ssh");
  if (!existsSync(dotSsh)) mkdirSync(dotSsh, { mode: 0o700 });
  const key = join(dotSsh, "id_test");
  execFileSync("ssh-keygen", ["-q", "-t", "ed25519", "-N", passphrase, "-f", key]);
  const hosts: Host[] = [];
  let config = "";
  for (const name of names) {
    const box = machine(newHome(), `${name}-tailnet`, await freePort());
    cleanup.push(() => reap(box));
    const reinstall = ownCli(box, name, releases);
    const sshd = await startSshd(join(box.state, "sshd"), box, readFileSync(`${key}.pub`, "utf8"));
    cleanup.push(sshd.stop);
    config += `Host ${name}
  HostName 127.0.0.1
  Port ${sshd.port}
  User ${userInfo().username}
  IdentityFile ${key}
  IdentitiesOnly yes
  IdentityAgent none
`;
    hosts.push({ ...box, reinstall, listener: () => listenerPid(box) });
  }
  writeFileSync(join(dotSsh, "config"), config);
  return { here, hosts };
}
