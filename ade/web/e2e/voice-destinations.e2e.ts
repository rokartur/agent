// Where "Transcribe with" sends a recording (VOX-01, plans/ade-t3-evidence/voice-destinations-w2.md): the cloud
// providers, with their keys in the system's keychain, and linked environments. The providers are one server of the
// test on 127.0.0.1 (`ADE_VOICE_CLOUD`) that answers as each one's API documents; no real account is used. The
// "microphone" is a stand-in ffmpeg that writes a tone, the keychain on macOS is one made in the test's own home, on
// Linux it is a stand-in secret-tool, and on Windows it is the runner's own Credential Manager.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import { delimiter, join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import type { ClientAccessView } from "../src/client-access-bindings";
import type { InvitationTicket, LinkedHostsView_Serialize } from "../src/linked-hosts-bindings";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { fakeTools, removeFakeTools } from "./media-fixtures";

const mac = process.platform === "darwin";
const win = process.platform === "win32";
const servers: (() => void)[] = [];
test.afterEach(() => {
  removeFakeTools();
  for (const close of servers.splice(0)) close();
});

const PROVIDERS = {
  openai: { option: "OpenAI", company: "OpenAI", path: "/openai/v1/audio/transcriptions", model: "gpt-transcribe" },
  xai: { option: "Grok", company: "xAI", path: "/xai/v1/stt", model: "grok-voice-transcribe-2.0" },
  elevenlabs: {
    option: "ElevenLabs",
    company: "ElevenLabs",
    path: "/elevenlabs/v1/speech-to-text",
    model: "scribe_v3",
  },
} as const;
type Provider = keyof typeof PROVIDERS;
const OPENROUTER = "/openrouter/api/v1/audio/transcriptions";

type Asked = { method: string; url: string; headers: IncomingHttpHeaders; body: Buffer };

/** Every provider on this computer, each under its name. `answers` may be changed while the test runs. */
async function standIn() {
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
      response.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const close = () => server.close().closeAllConnections();
  servers.push(close);
  return { at: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, asked, answers, close };
}

/** A second of a tone: 16 kHz, mono, 16-bit. */
function tone() {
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
function voiceTools(wav = tone()) {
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

const toolPath = (dir: string) =>
  [dir, ...(win ? (process.env.PATH ?? "").split(delimiter) : ["/usr/bin", "/bin", "/usr/sbin"])].join(delimiter);

const security = (home: string, ...args: string[]) =>
  spawnSync("/usr/bin/security", args, {
    env: { PATH: "/usr/bin:/bin", HOME: home, CFFIXED_USER_HOME: home },
    encoding: "utf8",
    timeout: 15_000,
  });

/** A home with one session, and on macOS an unlocked keychain of its own as the one its apps use. */
function voiceHome() {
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
function kept(home: string, provider: string) {
  const item = `agent-voice-${provider}`;
  if (mac) {
    const found = security(home, "find-generic-password", "-s", item, "-w");
    return found.status === 0 ? found.stdout.trimEnd() : undefined;
  }
  // Windows lists the item; it shows no secret, which the transcription requests prove instead.
  if (win) return spawnSync("cmdkey", [`/list:${item}`], { encoding: "utf8" }).stdout.includes(`target=${item}`);
  const file = join(home, "test-keyring", item);
  return existsSync(file) ? readFileSync(file, "utf8") : undefined;
}
const holds = (key: string) => (win ? true : key);
const nothing = win ? false : undefined;

/** The files under `home` that have `secret` in them, the keychain's own aside. */
function filesWith(home: string, secret: string) {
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

async function openVoicePage(page: Page) {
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

async function choose(page: Page, name: string, option: string | RegExp) {
  await page.getByRole("combobox", { name, exact: true }).click();
  await page.getByRole("option", { name: option }).click();
}

const leave = (settings: Locator) => settings.getByRole("button", { name: "Done", exact: true }).click();
const draftOf = (page: Page) => page.getByRole("textbox", { name: "Message", exact: true });

/** Records the tone and stops once ffmpeg has written it. */
async function dictate(page: Page, tools: ReturnType<typeof voiceTools>) {
  const captured = join(tools.dir, "captured");
  await draftOf(page).fill("");
  writeFileSync(captured, "");
  await page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
  await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
}

const form = (body: Buffer) =>
  body
    .toString("latin1")
    .split(/\r\n--/)
    .map((part) => /name="([^"]+)"[^]*?\r\n\r\n([^]*)$/.exec(part))
    .filter((part) => part !== null)
    .map(([, name, value]) => [name, value] as const);

test("a cloud provider is used only with a key, which stays in the system keychain", async ({ launch }) => {
  test.setTimeout(240_000);
  test.skip(win && !process.env.CI, "Credential Manager is the user's own, whatever the home.");
  const [home, tools, cloud] = [voiceHome(), voiceTools(), await standIn()];
  const env = { ADE_VOICE_CLOUD: cloud.at, PATH: toolPath(tools.dir) };
  let app = await launch(home, env);
  let settings = await openVoicePage(app.page);
  const keys: Record<Provider, string> = {
    openai: 'sk-test-"openai\\1',
    xai: "xai-test-key",
    elevenlabs: "eleven-test-key",
  };

  // Without a key nothing is recorded and nobody is asked: the note says what is missing.
  await choose(app.page, "Transcribe with", /^OpenAI \(not set up\)$/);
  const place = settings.locator("[data-voice-destination]");
  await expect(place).toHaveAttribute("data-key", "none");
  await expect(place).toContainText("sends your recording and vocabulary hints, including project names, to OpenAI.");
  await expect(
    invoke(app.page, "dictation_start", {
      channel: "__CHANNEL__:1",
      options: { mode: "transcribe", engine: "openai" },
    }),
  ).rejects.toThrow("cloud-failed: Add your OpenAI API key in Settings → Voice.");
  expect(existsSync(join(tools.dir, "captured"))).toBe(false);

  for (const [id, { option, company, path, model }] of Object.entries(PROVIDERS) as [
    Provider,
    (typeof PROVIDERS)[Provider],
  ][]) {
    settings = await openVoicePage(app.page).catch(() => settings);
    await choose(app.page, "Transcribe with", new RegExp(`^${option} \\(not set up\\)$`));
    await settings.getByLabel(`${company} API key`, { exact: true }).fill(keys[id]);
    await settings.getByRole("button", { name: "Save key", exact: true }).click();
    await expect(place).toContainText(`The ${company} API key is saved in the system keychain.`);
    await expect(settings.getByLabel(`${company} API key`, { exact: true })).toHaveValue("");
    expect(kept(home, id)).toBe(holds(keys[id]));
    await leave(settings);

    cloud.asked.length = 0;
    await dictate(app.page, tools);
    await expect(draftOf(app.page)).toHaveValue(`${id} heard this`);
    // One request, to that provider alone, with its key and the whole recording.
    expect(cloud.asked.map(({ method, url }) => `${method} ${url}`)).toEqual([`POST ${path}`]);
    const [{ headers, body }] = cloud.asked;
    expect(id === "elevenlabs" ? headers["xi-api-key"] : headers.authorization).toBe(
      id === "elevenlabs" ? keys[id] : `Bearer ${keys[id]}`,
    );
    const fields = form(body);
    expect(fields.find(([name]) => name === (id === "elevenlabs" ? "model_id" : "model"))?.[1]).toBe(model);
    expect(fields.at(-1)![0], "the file is last").toBe("file");
    expect(body.includes(tone())).toBe(true);
  }

  // A refused key ends the recording with a note that names the provider; no other place hears it.
  cloud.answers[PROVIDERS.elevenlabs.path] = [401, { detail: { status: "invalid_api_key", message: "acme secret" } }];
  cloud.asked.length = 0;
  await dictate(app.page, tools);
  const note = app.page.getByRole("alert").filter({ hasText: "ElevenLabs rejected this API key." });
  await expect(note).toBeVisible();
  await expect(note).not.toContainText("acme");
  await expect(draftOf(app.page)).toHaveValue("");
  expect(cloud.asked.map(({ url }) => url)).toEqual([PROVIDERS.elevenlabs.path]);
  expect(existsSync(join(tools.dir, "whisper-started"))).toBe(false);
  await app.quit();

  // The settings hold where a key is; no file but the keychain's holds the key itself.
  const stored = JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8")) as {
    cloudSpeechCredentials: Record<string, string>;
  };
  expect(stored.cloudSpeechCredentials).toEqual({
    openai: "keychain:agent-voice-openai",
    xai: "keychain:agent-voice-xai",
    elevenlabs: "keychain:agent-voice-elevenlabs",
  });
  expect(filesWith(home, "keychain:agent-voice-xai"), "the search finds what is there").not.toEqual([]);
  for (const key of ["openai\\1", keys.xai, keys.elevenlabs]) expect(filesWith(home, key)).toEqual([]);

  // After a restart the choice and the key are still there, and a removed key is gone from the keychain too.
  cloud.answers[PROVIDERS.elevenlabs.path] = [200, { text: "heard again" }];
  app = await launch(home, env);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "voice");
  await dictate(app.page, tools);
  await expect(draftOf(app.page)).toHaveValue("heard again");
  settings = await openVoicePage(app.page);
  for (const [id, { option, company }] of Object.entries(PROVIDERS)) {
    await choose(app.page, "Transcribe with", option);
    const now = settings.locator(`[data-voice-destination="${id}"]`);
    await expect(now).toHaveAttribute("data-key", "saved");
    await now.getByRole("button", { name: "Remove key", exact: true }).click();
    await expect(now).toContainText(`There is no ${company} API key yet`);
    expect(kept(home, id)).toBe(nothing);
  }
  await app.quit();
});

test("OpenRouter signs in with the browser or a code, and only a model without retention hears the user", async ({
  launch,
}) => {
  test.setTimeout(240_000);
  test.skip(win && !process.env.CI, "Credential Manager is the user's own, whatever the home.");
  const [home, tools, cloud] = [voiceHome(), voiceTools(), await standIn()];
  const browser = join(home, "browser.log");
  const env = { ADE_VOICE_CLOUD: cloud.at, ADE_FAKE_BROWSER: browser, PATH: toolPath(tools.dir) };
  /** The newest page the app opened, once there are `count`. */
  const opened = async (count: number) => {
    const pages = () => (existsSync(browser) ? readFileSync(browser, "utf8").split("\n").filter(Boolean) : []);
    await expect.poll(() => pages().length).toBe(count);
    return new URL(pages().at(-1)!);
  };
  let app = await launch(home, env);
  let settings = await openVoicePage(app.page);
  await choose(app.page, "Transcribe with", /^OpenRouter \(not set up\)$/);
  const place = settings.locator('[data-voice-destination="openrouter"]');
  await expect(place).toContainText("Agent requests zero data retention");

  // The browser comes back to this computer with a code, which is traded for a key with this sign-in's verifier.
  await place.getByRole("button", { name: "Sign in with OpenRouter", exact: true }).click();
  const page = await opened(1);
  expect(page.origin + page.pathname).toBe("https://openrouter.ai/auth");
  expect(page.searchParams.get("code_challenge_method")).toBe("S256");
  const back = new URL(page.searchParams.get("callback_url")!);
  expect(back.origin).toMatch(/^http:\/\/localhost:\d+$/);
  const returned = async (state: string) => {
    back.search = new URLSearchParams({ code: "code-1", state }).toString();
    return (await fetch(back)).status;
  };
  expect(await returned("another-state"), "a return of another sign-in changes nothing").toBe(404);
  await expect(place).toHaveAttribute("data-key", "none");
  expect(await returned(page.searchParams.get("state")!)).toBe(200);
  await expect(place).toHaveAttribute("data-key", "saved");
  const traded = cloud.asked.filter(({ url }) => url === "/openrouter/api/v1/auth/keys");
  expect(traded).toHaveLength(1);
  const trade = JSON.parse(traded[0].body.toString()) as { code: string; code_verifier: string };
  expect(trade.code).toBe("code-1");
  expect(createHash("sha256").update(trade.code_verifier).digest("base64url")).toBe(
    page.searchParams.get("code_challenge"),
  );
  expect(kept(home, "openrouter")).toBe(holds("sk-or-v1-signed-in"));

  // The models come from OpenRouter's list of those without retention; the one chosen hears the recording.
  await expect(place.getByRole("combobox", { name: "OpenRouter model" })).toContainText("Whisper Large V3 Turbo");
  expect(cloud.asked.find(({ url }) => url.includes("/models"))!.url).toContain("zdr=true");
  await choose(app.page, "OpenRouter model", "NVIDIA: Parakeet TDT");
  await leave(settings);
  await dictate(app.page, tools);
  await expect(draftOf(app.page)).toHaveValue("openrouter heard this");
  const sent = cloud.asked.filter(({ url }) => url === OPENROUTER);
  expect(sent).toHaveLength(1);
  expect(sent[0].headers.authorization).toBe("Bearer sk-or-v1-signed-in");
  const body = JSON.parse(sent[0].body.toString()) as { input_audio: { data: string } };
  expect(body).toMatchObject({ model: "nvidia/parakeet-tdt", provider: { zdr: true }, input_audio: { format: "wav" } });
  expect(Buffer.from(body.input_audio.data, "base64").equals(tone())).toBe(true);
  await app.quit();
  expect(filesWith(home, "sk-or-v1-signed-in")).toEqual([]);

  // A model taken off that list is not asked: the page says so, and a recording ends without being sent.
  cloud.answers["/openrouter/api/v1/models"] = [
    200,
    { data: [{ id: "openai/whisper-large-v3-turbo", name: "Whisper" }] },
  ];
  cloud.asked.length = 0;
  app = await launch(home, env);
  settings = await openVoicePage(app.page);
  await expect(settings.getByText("OpenRouter no longer lists nvidia/parakeet-tdt.")).toBeVisible();
  await leave(settings);
  await app.page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(
    app.page.getByRole("alert").filter({ hasText: "The chosen model isn’t available on OpenRouter." }),
  ).toBeVisible();
  expect(cloud.asked.filter(({ url }) => url === OPENROUTER)).toEqual([]);

  // Where the browser cannot come back, OpenRouter shows a code. A refused one ends the sign-in and keeps the old key.
  await openVoicePage(app.page);
  const again = app.page.locator('[data-voice-destination="openrouter"]');
  const paste = async (count: number, code: string) => {
    await again.getByRole("button", { name: /^(Sign in with OpenRouter|Sign in again)$/ }).click();
    await opened(count);
    await again.getByRole("button", { name: "Use a code instead" }).click();
    expect((await opened(count + 1)).searchParams.has("callback_url")).toBe(false);
    await again.getByLabel("Code from OpenRouter").fill(code);
    await again.getByRole("button", { name: "Finish", exact: true }).click();
  };
  cloud.answers["/openrouter/api/v1/auth/keys"] = [403, { error: "invalid code" }];
  await paste(2, "wrong");
  await expect(again.getByRole("alert").filter({ hasText: "OpenRouter didn’t accept this sign-in." })).toBeVisible();
  expect(kept(home, "openrouter")).toBe(holds("sk-or-v1-signed-in"));
  cloud.answers["/openrouter/api/v1/auth/keys"] = [200, { key: "sk-or-v1-by-code" }];
  await paste(4, "right");
  await expect(again.getByLabel("Code from OpenRouter")).toHaveCount(0);
  await expect(again).toHaveAttribute("data-key", "saved");
  if (!win) await expect.poll(() => kept(home, "openrouter")).toBe("sk-or-v1-by-code");
  await again.getByRole("button", { name: "Remove key", exact: true }).click();
  await expect(again).toHaveAttribute("data-key", "none");
  expect(kept(home, "openrouter")).toBe(nothing);
  await app.quit();
});

const call = <T>(page: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(page, command, args) as Promise<T>;

/** Lets `from` work on `to` and calls it `name` there; returns the link's id. */
async function link(from: Page, to: Page, name: string) {
  const { local } = await call<ClientAccessView>(to, "client_access_enable", { enabled: true });
  for (const page of [from, to]) await call(page, "linked_hosts_enable", { enabled: true });
  const ticket = await call<InvitationTicket>(to, "linked_hosts_invite", { label: "", access: "auto", pr: "off" });
  const before = (await call<LinkedHostsView_Serialize>(from, "linked_hosts_view")).links.map(({ id }) => id);
  await call(from, "linked_hosts_link", { address: local, code: ticket.code, access: "auto", pr: "off", back: null });
  const { links } = await call<LinkedHostsView_Serialize>(from, "linked_hosts_view");
  const { id } = links.find((one) => !before.includes(one.id))!;
  await call(from, "linked_hosts_describe", { id, name, icon: "server" });
  return id;
}

test("the environment chosen transcribes; when it is gone the error names it and no other place hears the user", async ({
  launch,
}) => {
  test.setTimeout(240_000);
  const [home, tools, cloud] = [voiceHome(), voiceTools(), await standIn()];
  const captured = join(tools.dir, "captured");
  // A local model is ready too, so a silent switch would have a place to go.
  mkdirSync(join(home, ".agents", "models"), { recursive: true });
  writeFileSync(join(home, ".agents", "models", "ggml-tiny.bin"), "made-up tiny");
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ voice_model: "tiny" }));
  const here = await launch(home, { ADE_VOICE_CLOUD: cloud.at, PATH: toolPath(tools.dir) });
  const studio = await launch(newHome(), { ADE_FAKE_DICTATION: "heard on Studio" });
  const attic = await launch(newHome(), { ADE_FAKE_DICTATION: "heard in the attic" });
  await link(here.page, studio.page, "Studio");
  await link(here.page, attic.page, "Attic");

  const settings = await openVoicePage(here.page);
  await choose(here.page, "Transcribe with", "Studio");
  await expect(settings.locator('[data-voice-destination^="environment:"]')).toContainText(
    "If Studio does not answer, dictation ends with an error and nothing else is used instead.",
  );
  await leave(settings);
  await dictate(here.page, tools);
  await expect(draftOf(here.page)).toHaveValue("heard on Studio");

  // Studio goes away; the attic and this computer's own model could still take the recording.
  await studio.quit();
  await draftOf(here.page).fill("");
  writeFileSync(captured, "");
  await here.page.getByRole("button", { name: "Start voice input", exact: true }).click();
  const gone = here.page.getByRole("alert").filter({ hasText: /Studio did not answer/ });
  await expect(gone).toBeVisible({ timeout: 30_000 });
  await expect(here.page.locator("[data-voice]")).toHaveAttribute("data-voice", "error");
  await expect(draftOf(here.page)).toHaveValue("");
  await gone.getByRole("button", { name: "Try again" }).click();
  await expect(gone).toBeVisible({ timeout: 30_000 });
  await expect(draftOf(here.page)).toHaveValue("");
  expect(existsSync(join(tools.dir, "whisper-started")), "this computer's engine did not step in").toBe(false);
  expect(cloud.asked, "no provider was asked").toEqual([]);
  expect(readdirSync(join(home, ".agents", "voice")), "the recording is gone").toEqual([]);

  // The other one works when the user, not the app, chooses it.
  await openVoicePage(here.page);
  await choose(here.page, "Transcribe with", "Attic");
  await leave(here.page.getByRole("region", { name: "Settings" }));
  await dictate(here.page, tools);
  await expect(draftOf(here.page)).toHaveValue("heard in the attic");

  // A link removed while chosen stays the choice, named for what it is.
  const { links } = await call<LinkedHostsView_Serialize>(here.page, "linked_hosts_view");
  await call(here.page, "linked_hosts_forget", { id: links.find(({ label }) => label === "Attic")!.id });
  await openVoicePage(here.page);
  await expect(here.page.getByRole("combobox", { name: "Transcribe with", exact: true })).toContainText(
    "Environment no longer linked",
  );
  await leave(here.page.getByRole("region", { name: "Settings" }));
  await here.page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(
    here.page.getByRole("alert").filter({ hasText: "The environment chosen in Settings → Voice is no longer linked." }),
  ).toBeVisible();
  await here.quit();
  await attic.quit();
});

// Opt-in, on a machine with whisper-server: a 16 kHz mono WAV that says the sentence below, and a real ggml-tiny-q5_1.
const speech = process.env.ADE_E2E_SPEECH_WAV;
const ggml = process.env.ADE_E2E_GGML_TINY;
if (speech && ggml && !win)
  test("a linked environment transcribes synthetic speech with its own Whisper model", async ({ launch }) => {
    test.setTimeout(240_000);
    const [home, there, tools] = [voiceHome(), newHome(), voiceTools(readFileSync(speech))];
    const real = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].join(delimiter);
    mkdirSync(join(there, ".agents", "models"), { recursive: true });
    copyFileSync(ggml, join(there, ".agents", "models", "ggml-tiny-q5_1.bin"));
    writeFileSync(join(there, ".agents", "settings.json"), JSON.stringify({ voice_model: "tiny-q5_1" }));
    const here = await launch(home, { PATH: toolPath(tools.dir) });
    const studio = await launch(there, { PATH: real });
    await link(here.page, studio.page, "Studio");
    const settings = await openVoicePage(here.page);
    await choose(here.page, "Transcribe with", "Studio");
    await leave(settings);
    await dictate(here.page, tools);
    await expect(draftOf(here.page)).toHaveValue(/This is a test of the local speech recognition system/i, {
      timeout: 60_000,
    });
    expect(existsSync(join(tools.dir, "whisper-started")), "nothing was transcribed here").toBe(false);
    await here.quit();
    await studio.quit();
  });
