// Where "Transcribe with" sends a recording (VOX-01, plans/ade-t3-evidence/voice-destinations-w2.md): the cloud
// providers, with their keys in the system's keychain, and linked environments. The providers are one server of the
// test on 127.0.0.1 (`ADE_VOICE_CLOUD`) that answers as each one's API documents; no real account is used. The
// "microphone" is a stand-in ffmpeg that writes a tone, the keychain on macOS is one made in the test's own home, on
// Linux it is a stand-in secret-tool, and on Windows it is the runner's own Credential Manager.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import type { ClientAccessView } from "../src/client-access-bindings";
import type { InvitationTicket, LinkedHostsView_Serialize } from "../src/linked-hosts-bindings";
import { expect, invoke, newHome, test } from "./app";
import { removeFakeTools } from "./media-fixtures";
import {
  OPENROUTER,
  choose,
  closeServers,
  filesWith,
  holds,
  kept,
  leave,
  nothing,
  openVoicePage,
  standIn,
  tone,
  toolPath,
  voiceHome,
  voiceTools,
  win,
} from "./voice-fixtures";

test.afterEach(() => {
  removeFakeTools();
  closeServers();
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

const draftOf = (page: Page) => page.getByRole("textbox", { name: "Message", exact: true });

/** Starts a recording of the tone. */
async function record(page: Page, tools: ReturnType<typeof voiceTools>) {
  const captured = join(tools.dir, "captured");
  await draftOf(page).fill("");
  writeFileSync(captured, "");
  await page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
}

/** Records the tone and stops. */
async function dictate(page: Page, tools: ReturnType<typeof voiceTools>) {
  await record(page, tools);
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

  // A key replaced while the user speaks: the recording is sent with neither, and the next one with the new key.
  cloud.asked.length = 0;
  await record(app.page, tools);
  // Time to read the key of now from the keychain.
  await app.page.waitForTimeout(2_000);
  keys.elevenlabs = "eleven-other-key";
  await invoke(app.page, "voice_cloud_key_set", { provider: "elevenlabs", key: keys.elevenlabs });
  await app.page.getByRole("button", { name: "Stop voice input", exact: true }).click();
  await expect(
    app.page.getByRole("alert").filter({ hasText: "The ElevenLabs key changed before your recording was sent." }),
  ).toBeVisible();
  expect(cloud.asked).toEqual([]);
  await dictate(app.page, tools);
  await expect(draftOf(app.page)).toHaveValue("elevenlabs heard this");
  expect(cloud.asked.map(({ headers }) => headers["xi-api-key"])).toEqual([keys.elevenlabs]);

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
