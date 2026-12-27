// What the specs of the voices away from this device share: the providers as one server of the test, the stand-in tools
// and a home with a keychain of its own.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync } from "node:fs";
import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import { delimiter, join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, newHome, seedIndex } from "./app";
import { fakeTools } from "./media-fixtures";

export const mac = process.platform === "darwin";
export const win = process.platform === "win32";
const servers: (() => void)[] = [];
/** For `test.afterEach`. */
export const closeServers = () => {
  for (const close of servers.splice(0)) close();
};

export const OPENROUTER = "/openrouter/api/v1/audio/transcriptions";

type Asked = { method: string; url: string; headers: IncomingHttpHeaders; body: Buffer };

/** Every provider on this computer, each under its name. `answers` may be changed while the test runs. */
export async function standIn() {
  const asked: Asked[] = [];
  const answers: Record<string, [number, unknown]> = {
    "/openai/v1/audio/transcriptions": [200, { text: "openai heard this" }],
    "/xai/v1/stt": [200, { text: "xai heard this", language: "en", duration: 1 }],
    "/elevenlabs/v1/speech-to-text": [200, { text: "elevenlabs heard this", language_code: "eng", words: [] }],
    [OPENROUTER]: [200, { text: "openrouter heard this" }],
    "/openrouter/api/v1/models": [
      200,
      {
        data: [
          { id: "openai/whisper-large-v3-turbo", name: "OpenAI: Whisper Large V3 Turbo" },
          { id: "nvidia/parakeet-tdt", name: "NVIDIA: Parakeet TDT" },
        ],
      },
    ],
    "/openrouter/api/v1/auth/keys": [200, { key: "sk-or-v1-signed-in" }],
  };
  const server = createServer((request, response) => {
    const chunks: Buffer[] = [];
    request.on("data", (chunk: Buffer) => chunks.push(chunk));
    request.on("end", () => {
      asked.push({
        method: request.method!,
        url: request.url!,
        headers: request.headers,
        body: Buffer.concat(chunks),
      });
      const [status, body] = answers[request.url!.split("?")[0]] ?? [404, { error: "no such path" }];
      if (Buffer.isBuffer(body)) response.writeHead(status, { "content-type": "audio/pcm;rate=24000" }).end(body);
      else response.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const close = () => server.close().closeAllConnections();
  servers.push(close);
  return { at: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, asked, answers, close };
}

/** A second of a tone: 16 kHz, mono, 16-bit. */
export function tone() {
  const data = Buffer.alloc(32_000);
  for (let at = 0; at < 16_000; at++) data.writeInt16LE(Math.round(8_000 * Math.sin(at / 6)), at * 2);
  const head = Buffer.alloc(44);
  head.write("RIFF", 0, "latin1");
  head.writeUInt32LE(36 + data.length, 4);
  head.write("WAVEfmt ", 8, "latin1");
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(16_000, 24);
  head.writeUInt32LE(32_000, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36, "latin1");
  head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}

/** Stand-ins for ffmpeg, whisper-server and, on Linux, secret-tool. `whisper-started` tells a local engine ran. */
export function voiceTools(wav = tone()) {
  const tools = fakeTools();
  tools.file("sample.wav", wav);
  if (win) {
    // Windows PowerShell's compiler makes a program: a script cannot stand in for ffmpeg.exe there.
    const source = `using System; using System.IO;
public static class Recorder {
  public static int Main(string[] args) {
    if (Array.IndexOf(args, "-list_devices") >= 0) {
      Console.Error.WriteLine("[dshow @ 0] \\"Test microphone\\" (audio)");
      Console.Error.WriteLine("[dshow @ 0]   Alternative name \\"@device_cm_test\\"");
      return 1;
    }
    string here = AppDomain.CurrentDomain.BaseDirectory;
    using (FileStream to = new FileStream(args[args.Length - 1], FileMode.Create, FileAccess.Write, FileShare.ReadWrite)) {
      byte[] sound = File.ReadAllBytes(Path.Combine(here, "sample.wav"));
      to.Write(sound, 0, sound.Length);
    }
    File.WriteAllText(Path.Combine(here, "captured"), String.Join(" ", args));
    Console.OpenStandardInput().ReadByte();
    return 0;
  }
}`;
    tools.file("recorder.cs", source);
    const made = spawnSync(
      "powershell.exe",
      [
        "-NoProfile",
        "-Command",
        "Add-Type -TypeDefinition (Get-Content -Raw recorder.cs) -OutputAssembly ffmpeg.exe -OutputType ConsoleApplication",
      ],
      { cwd: tools.dir, encoding: "utf8" },
    );
    expect(existsSync(join(tools.dir, "ffmpeg.exe")), made.stderr).toBe(true);
    return tools;
  }
  tools.tool(
    "ffmpeg",
    `for last; do :; done
here="$(dirname "$0")"
cat "$here/sample.wav" > "$last"
touch "$here/captured"
dd bs=1 count=1 >/dev/null 2>&1`,
  );
  tools.tool("whisper-server", `touch "$(dirname "$0")/whisper-started"\nsleep 30`);
  if (!mac)
    tools.tool(
      "secret-tool",
      `keys="$HOME/test-keyring"
mkdir -p "$keys"
for last; do :; done
case "$1" in
  store) cat > "$keys/$last" ;;
  lookup) cat "$keys/$last" 2>/dev/null ;;
  clear) rm "$keys/$last" 2>/dev/null ;;
esac`,
    );
  return tools;
}

export const toolPath = (dir: string) =>
  [dir, ...(win ? (process.env.PATH ?? "").split(delimiter) : ["/usr/bin", "/bin", "/usr/sbin"])].join(delimiter);

const security = (home: string, ...args: string[]) =>
  spawnSync("/usr/bin/security", args, {
    env: { PATH: "/usr/bin:/bin", HOME: home, CFFIXED_USER_HOME: home },
    encoding: "utf8",
    timeout: 15_000,
  });

/** A home with one session, and on macOS an unlocked keychain of its own as the one its apps use. */
export function voiceHome() {
  const home = newHome();
  seedIndex(home, [
    { id: "voice", title: "Voice", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  if (mac) {
    const chain = join(home, "Library", "Keychains", "ade-e2e.keychain-db");
    mkdirSync(join(home, "Library", "Keychains"), { recursive: true });
    mkdirSync(join(home, "Library", "Preferences"), { recursive: true });
    for (const args of [
      ["create-keychain", "-p", "test", chain],
      ["list-keychains", "-d", "user", "-s", chain],
      ["default-keychain", "-d", "user", "-s", chain],
      ["set-keychain-settings", chain],
      ["unlock-keychain", "-p", "test", chain],
    ])
      expect(security(home, ...args), args[0]).toMatchObject({ status: 0 });
    expect(security(home, "default-keychain", "-d", "user").stdout).toContain(home);
  }
  return home;
}

/** What the system's keychain holds for a provider; undefined for nothing. */
export function kept(home: string, provider: string) {
  const item = `agent-voice-${provider}`;
  if (mac) {
    const found = security(home, "find-generic-password", "-s", item, "-w");
    return found.status === 0 ? found.stdout.trimEnd() : undefined;
  }
  // Windows lists the item; it shows no secret, which the transcription requests prove instead.
  if (win)
    return new RegExp(`Target: .*${item}`).test(spawnSync("cmdkey", [`/list:${item}`], { encoding: "utf8" }).stdout);
  const file = join(home, "test-keyring", item);
  return existsSync(file) ? readFileSync(file, "utf8") : undefined;
}
export const holds = (key: string) => (win ? true : key);
export const nothing = win ? false : undefined;

/** The files under `home` that have `secret` in them, the keychain's own aside. */
export function filesWith(home: string, secret: string) {
  const found: string[] = [];
  const look = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.name === "Keychains" || entry.name === "test-keyring") continue;
      try {
        if (entry.isDirectory()) look(path);
        else if (entry.isFile() && statSync(path).size < 64 * 1024 * 1024 && readFileSync(path).includes(secret))
          found.push(path);
      } catch {
        // Removed since it was listed, or held by a helper of CEF.
      }
    }
  };
  look(home);
  return found;
}

export async function openVoicePage(page: Page) {
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "voice");
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Voice", exact: true })
    .click();
  await expect(settings.locator("[data-voice-settings]")).toBeVisible();
  return settings;
}

export async function choose(page: Page, name: string, option: string | RegExp) {
  await page.getByRole("combobox", { name, exact: true }).click();
  // Lists that are closed name their options too, and "Characters" has "Ara" in it.
  await page.getByRole("option", { name: option, exact: true }).click();
}

export const leave = (settings: Locator) => settings.getByRole("button", { name: "Done", exact: true }).click();
