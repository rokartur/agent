// The microphone on Linux through a real PulseAudio server and the real ffmpeg (WIN-29): a recording outlives a server
// that goes away before the first sound, once, on the same microphone. The server is the test's own, on a socket or a
// loopback port of its own; its microphones are pipes, so no device and no sound server of this machine is opened.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createWriteStream, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type AddressInfo } from "node:net";
import { delimiter, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { expect, newHome, seedIndex, test } from "./app";
import { addMenu, attached, storedBlobs } from "./media-fixtures";

test.skip(process.platform !== "linux", "PulseAudio is the sound server of Linux");

const which = (tool: string) => execFileSync("which", [tool], { encoding: "utf8" }).trim();

/** The seconds of a recording and its loudest sample, 0 to 1. */
function heard(path: string) {
  const wav = readFileSync(path);
  const samples = wav.subarray(wav.indexOf("data") + 8);
  let peak = 0;
  for (let at = 0; at + 1 < samples.length; at += 2) peak = Math.max(peak, Math.abs(samples.readInt16LE(at)));
  return { seconds: samples.length / 32_000, peak: peak / 32_768 };
}

class Pulse {
  readonly dir = mkdtempSync("/tmp/ade-t3-pulse-");
  readonly env: Record<string, string>;
  private readonly port?: number;
  private server?: ChildProcess;

  /** With a `port` the server wants a cookie the app does not have, so it turns the app away. */
  constructor(port?: number) {
    this.port = port;
    for (const name of ["server", "app"]) writeFileSync(join(this.dir, `${name}.cookie`), randomBytes(256));
    this.env = {
      PULSE_SERVER: port ? `tcp:127.0.0.1:${port}` : `unix:${this.dir}/pulse.sock`,
      PULSE_COOKIE: join(this.dir, "app.cookie"),
    };
  }

  async start() {
    const pipe = (name: string) =>
      `module-pipe-source source_name=${name} file=${this.dir}/${name} format=s16le rate=16000 channels=1`;
    const protocol = this.port
      ? `module-native-protocol-tcp port=${this.port} listen=127.0.0.1 auth-cookie=${this.dir}/server.cookie`
      : `module-native-protocol-unix socket=${this.dir}/pulse.sock`;
    // PulseAudio makes its pipes anew and does not start over those a crash left behind.
    for (const name of ["desk-mic", "studio-mic"]) rmSync(join(this.dir, name), { force: true });
    // The first source is the system's default microphone, and nobody speaks into it.
    const modules = [protocol, pipe("desk-mic"), pipe("studio-mic")].flatMap((module) => ["-L", module]);
    this.server = spawn(
      "pulseaudio",
      ["-n", "--daemonize=no", "--use-pid-file=no", "--exit-idle-time=-1", ...modules],
      { env: { PATH: process.env.PATH, HOME: this.dir, XDG_RUNTIME_DIR: this.dir }, stdio: "ignore" },
    );
    await expect.poll(() => this.pactl("info", "server.cookie")).toContain("Server Name");
  }

  async kill() {
    const closed = once(this.server!, "close");
    this.server!.kill("SIGKILL");
    await closed;
  }

  pactl(command: string, cookie = "app.cookie") {
    try {
      const env = { ...process.env, ...this.env, HOME: this.dir, PULSE_COOKIE: join(this.dir, cookie) };
      return execFileSync("pactl", command.split(" "), { env, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
    } catch {
      return "";
    }
  }

  /** The app's ffmpeg records from the server. */
  capturing = () => expect.poll(() => this.pactl("list short source-outputs"), { timeout: 10_000 }).not.toBe("");

  /** A tone into the studio microphone until the returned function is called. */
  speak() {
    const mic = createWriteStream(join(this.dir, "studio-mic"));
    // The server that read the pipe may be gone.
    mic.on("error", () => {});
    const tone = Buffer.alloc(3200);
    for (let at = 0; at < 1600; at++) tone.writeInt16LE(Math.round(9000 * Math.sin((at * 2 * Math.PI) / 40)), at * 2);
    const timer = setInterval(() => mic.writableLength < 64_000 && mic.write(tone), 50);
    return () => {
      clearInterval(timer);
      mic.destroy();
    };
  }

  close() {
    this.server?.kill("SIGKILL");
    rmSync(this.dir, { recursive: true, force: true });
  }
}

/** A home whose `ffmpeg` is this machine's own behind a note of how it was started. */
function ready() {
  const home = newHome();
  seedIndex(home, [
    { id: "voice", title: "Voice", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const bin = join(home, "bin");
  mkdirSync(bin);
  const calls = join(home, "ffmpeg-calls");
  writeFileSync(join(bin, "ffmpeg"), `#!/bin/sh\necho "$*" >> "${calls}"\nexec "${which("ffmpeg")}" "$@"\n`, {
    mode: 0o755,
  });
  return {
    home,
    path: [bin, process.env.PATH].join(delimiter),
    /** The input of each start of ffmpeg. */
    inputs: () =>
      existsSync(calls)
        ? readFileSync(calls, "utf8")
            .trim()
            .split("\n")
            .map((line) => /-f pulse -i (\S+)/.exec(line)?.[1])
        : [],
  };
}

test("WIN-29 a recording outlives a sound server that restarts before the first sound, once, on its microphone", async ({
  launch,
}) => {
  const pulse = new Pulse();
  const { home, path, inputs } = ready();
  let hush = () => {};
  try {
    await pulse.start();
    const { page, quit } = await launch(home, { ...pulse.env, PATH: path });
    const dialog = page.getByRole("dialog", { name: "Record audio" });
    const face = dialog.getByRole("group", { name: "Audio recording" });
    const record = async () => {
      await dialog.getByRole("button", { name: "Start recording" }).click();
      await expect(face.getByRole("status")).toHaveText("Recording…");
      await pulse.capturing();
    };

    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Voice", exact: true })
      .click();
    await settings.getByRole("button", { name: "Locate microphones" }).click();
    await settings.getByRole("button", { name: "Add microphone studio-mic" }).click();
    await settings.getByRole("button", { name: "Done", exact: true }).click();

    // The server crashes and, as under systemd, is back a moment later: the recording goes on by itself.
    await addMenu(page, "Record audio");
    await record();
    expect(inputs()).toEqual(["studio-mic"]);
    await pulse.kill();
    await delay(100);
    await pulse.start();
    await pulse.capturing();
    hush = pulse.speak();
    await delay(1500);
    await expect(face.getByRole("status")).toHaveText("Recording…");
    await dialog.getByRole("button", { name: "Stop and attach" }).click();
    await expect(dialog).toHaveCount(0);
    hush();
    await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(1);
    await expect.poll(() => storedBlobs(home, ".wav")).toHaveLength(1);
    const { seconds, peak } = heard(storedBlobs(home, ".wav")[0]!);
    expect(seconds).toBeGreaterThan(0.5);
    expect(peak).toBeGreaterThan(0.2);
    expect(inputs()).toEqual(["studio-mic", "studio-mic"]);

    // A server that broke off after the first sound is not asked again.
    await addMenu(page, "Record audio");
    await record();
    hush = pulse.speak();
    await delay(1000);
    await pulse.kill();
    hush();
    await expect(dialog.getByRole("alert")).toContainText("Recording failed");
    await delay(700);
    expect(inputs()).toHaveLength(3);

    // A server that stays away is asked once more, then the dialog says what is wrong and can start anew.
    await pulse.start();
    await record();
    await pulse.kill();
    await expect(dialog.getByRole("alert")).toContainText("No microphone");
    await expect(dialog.getByText("No microphone input device is available.", { exact: true })).toBeVisible();
    await delay(700);
    expect(inputs()).toEqual(Array(5).fill("studio-mic"));
    await expect(dialog.getByRole("button", { name: "Start recording" })).toBeEnabled();
    expect(storedBlobs(home, ".wav")).toHaveLength(1);
    await quit();
  } finally {
    hush();
    pulse.close();
  }
});

test("WIN-29 a sound server that turns the app away is asked once, and the error says what to do", async ({
  launch,
}) => {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const { port } = probe.address() as AddressInfo;
  probe.close();
  const pulse = new Pulse(port);
  const { home, path, inputs } = ready();
  try {
    await pulse.start();
    const { page, quit } = await launch(home, { ...pulse.env, PATH: path });
    const dialog = page.getByRole("dialog", { name: "Record audio" });
    await addMenu(page, "Record audio");
    await dialog.getByRole("button", { name: "Start recording" }).click();
    await expect(dialog.getByRole("alert")).toContainText("Mic blocked");
    await expect(
      dialog.getByText("Allow Agent to use the microphone in your system sound settings, then try again.", {
        exact: true,
      }),
    ).toBeVisible();
    // Only a Mac has a page of settings to open.
    await expect(dialog.getByRole("button", { name: "Open settings" })).toHaveCount(0);
    await delay(700);
    expect(inputs()).toEqual(["default"]);
    await quit();
  } finally {
    pulse.close();
  }
});
