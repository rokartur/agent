// What reads replies aloud beside the system's voices (VOX-10, plans/ade-t3-evidence/read-aloud-engines-w2.md): Grok
// TTS, OpenRouter and ElevenLabs, answered by a server of the test as each one's API documents, and the local models.
// And the word that is marked meanwhile (VOX-11, plans/ade-t3-evidence/word-timing-w2.md).
// The app plays what it gets, into an output of the test that keeps time and makes no sound.
import { existsSync, mkdirSync, readFileSync, rmSync, truncateSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, invoke, seedSession, test } from "./app";
import { removeFakeTools } from "./media-fixtures";
import {
  choose,
  closeServers,
  filesWith,
  holds,
  kept,
  leave,
  nothing,
  openVoicePage,
  standIn,
  toolPath,
  voiceHome,
  voiceTools,
  win,
} from "./voice-fixtures";

test.afterEach(() => {
  removeFakeTools();
  closeServers();
});

const FIRST = "The build passes now.";
const REST = `${"Each test of the parser was run again and none of them failed. ".repeat(2)}You can merge it.`;
const REPLY = `${FIRST} ${REST}`;

/** `seconds` of a tone as a provider's samples: 24 kHz, mono, 16-bit. */
function samples(seconds: number) {
  const data = Buffer.alloc(Math.round(24_000 * seconds) * 2);
  for (let at = 0; at < data.length / 2; at++) data.writeInt16LE(Math.round(6_000 * Math.sin(at / 8)), at * 2);
  return data;
}

/** The library of the local voices, in their folder. */
const library = { darwin: "libaudiocpp.0.1.0.dylib", win32: "audiocpp.dll" }[process.platform as string];
const ENGINE = join("engine-t3-2026.11.30", "libs", library ?? "libaudiocpp.so.0.1.0");

type Played = { rate: number; seconds: number; level: number };

/** Sends the page's sounds to an output without a device and notes each that plays: how long it is and how loud its
 * samples are. A computer of a CI has no sound device, or one whose output opens after minutes. */
const listen = (page: Page) =>
  page.evaluate(() => {
    const played: Played[] = [];
    const output = new AudioContext({ sinkId: { type: "none" } } as AudioContextOptions);
    const connected = new WeakSet<HTMLMediaElement>();
    Object.assign(window, { __played: played, __output: output });
    // The page may not fetch a blob, so each is kept as it is made.
    const made = new Map<string, Blob>();
    const create = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (blob: Blob) => {
      const url = create(blob);
      made.set(url, blob);
      return url;
    };
    const play = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = async function (this: HTMLMediaElement) {
      if (!connected.has(this)) output.createMediaElementSource(this).connect(output.destination);
      connected.add(this);
      const wav = await made.get(this.src)!.arrayBuffer();
      const sound = new Int16Array(wav, 44, Math.floor((wav.byteLength - 44) / 2));
      const seconds = sound.length / new DataView(wav).getUint32(24, true);
      const level = Math.sqrt(sound.reduce((sum, sample) => sum + (sample / 32768) ** 2, 0) / sound.length);
      played.push({ rate: this.playbackRate, seconds, level });
      return play.call(this);
    };
  });
/** How long a sound may take to its end: the output without a device keeps time of its own, on a busy Mac ten times
 * slower than the clock. */
const PLAYED = { timeout: 60_000 };
const played = (page: Page) => page.evaluate(() => (window as unknown as { __played: Played[] }).__played);

/** Stops the output of `listen`, as a sound device that hangs does, or lets it go on. */
const hang = (page: Page, still: boolean) =>
  page.evaluate((still) => {
    const { __output: output } = window as unknown as { __output: AudioContext };
    return still ? output.suspend() : output.resume();
  }, still);

const prefs = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem("agent.media.prefs.v1") ?? "{}") as Record<string, unknown>);

/** Notes each word the bar shows, and how far the sound was then. */
const follow = (page: Page) =>
  page.evaluate(() => {
    const words: Marked[] = [];
    Object.assign(window, { __marked: words });
    const playing: { sound?: HTMLMediaElement } = {};
    const play = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function (this: HTMLMediaElement) {
      playing.sound = this;
      return play.call(this);
    };
    new MutationObserver(() => {
      const word = document.querySelector('[role="toolbar"][aria-label="Read aloud"] span[aria-hidden]')?.textContent;
      if (word && playing.sound && word !== words.at(-1)?.word) words.push({ word, at: playing.sound.currentTime });
    }).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
type Marked = { word: string; at: number };
const marked = (page: Page) =>
  page.evaluate(() => (window as unknown as { __marked: Marked[] }).__marked.splice(0) as Marked[]);

/** A reply with words the timing can find and words it cannot: numbers, Japanese and Russian. */
const MIXED = "The build passes now. 設定 was read from 25 files, and then привет ends the line.";
const MIXED_WORDS = MIXED.match(/[\p{L}\p{N}]+/gu)!;

function readingHome(reply = REPLY) {
  const home = voiceHome();
  const events = [
    { type: "user", text: "Fix the build", attachments: [] },
    { type: "agent_text", text: reply },
  ];
  seedSession(
    home,
    "voice",
    events.map((event, seq) => ({ seq, at: 1_000 * seq, event })),
  );
  return home;
}

const barOf = (page: Page) => page.getByRole("toolbar", { name: "Read aloud" });
/** What the bar says, a failure's reason too, so a test that waits for reading shows why it did not start. */
const saidBy = (bar: Locator) => bar.getByRole("status").or(bar.getByRole("alert"));

async function readReply(page: Page) {
  const reply = page.getByTestId("chat").locator('[data-row="text"]');
  await reply.hover();
  await reply.getByRole("button", { name: "Read aloud", exact: true }).click();
}

const PROVIDERS = {
  xai: { option: "Grok TTS", company: "xAI", key: "xai-test-key", path: "/xai/v1/tts", voice: "Ara" },
  elevenlabs: {
    option: "ElevenLabs",
    company: "ElevenLabs",
    key: "eleven-test-key",
    path: "/elevenlabs/v1/text-to-speech/voice2",
    voice: "My own voice",
  },
  openrouter: {
    option: "OpenRouter",
    company: "OpenRouter",
    key: "sk-or-v1-test",
    path: "/openrouter/api/v1/audio/speech",
    voice: "nova",
  },
} as const;

test("a cloud voice reads replies once it has a key, and without one the settings say so, not the reading", async ({
  launch,
}) => {
  test.setTimeout(400_000);
  test.skip(win && !process.env.CI, "Credential Manager is the user's own, whatever the home.");
  const [home, tools, cloud] = [readingHome(), voiceTools(), await standIn()];
  const sound = samples(1.5);
  Object.assign(cloud.answers, {
    "/xai/v1/tts": [200, sound],
    "/xai/v1/tts/voices": [
      200,
      {
        voices: [
          { voice_id: "ara", name: "Ara" },
          { voice_id: "eve", name: "Eve" },
        ],
      },
    ],
    "/elevenlabs/v1/text-to-speech/voice2": [200, sound],
    "/elevenlabs/v1/models": [
      200,
      [{ model_id: "eleven_multilingual_v2", name: "Multilingual v2", can_do_text_to_speech: true }],
    ],
    "/elevenlabs/v2/voices": [
      200,
      {
        voices: [
          { voice_id: "JBFqnCBsd6RMkjVDRZzb", name: "George" },
          { voice_id: "voice2", name: "My own voice" },
        ],
      },
    ],
    "/openrouter/api/v1/audio/speech": [200, sound],
    "/openrouter/api/v1/models": [
      200,
      {
        data: [
          { id: "openai/tts-1", name: "OpenAI: TTS-1", supported_voices: ["alloy", "nova"] },
          { id: "qwen/qwen-audio-3.0-tts-flash", name: "Qwen: Audio", supported_voices: ["Cherry"] },
        ],
      },
    ],
  });
  const spoken = () => cloud.asked.filter(({ method }) => method === "POST");
  const { page, quit } = await launch(home, { ADE_VOICE_CLOUD: cloud.at, PATH: toolPath(tools.dir) });
  await listen(page);
  const settings = await openVoicePage(page);
  const section = settings.getByRole("region", { name: "Read aloud", exact: true });
  const bar = barOf(page);

  for (const [id, { option, company, key, path, voice }] of Object.entries(PROVIDERS)) {
    if (id !== "xai") await openVoicePage(page);
    const before = (await prefs(page)).readAloudEngine;
    await choose(page, "Read with", option);
    const own = section.locator(`[data-read-aloud="${id}"]`);
    await expect(own).toContainText(`The text of each reply you read aloud goes to ${company}`);
    await expect(own).toContainText(`There is no ${company} API key yet, so it cannot read aloud.`);
    // Looking at it changes nothing: the voice before goes on until there is a key.
    expect((await prefs(page)).readAloudEngine).toBe(before);
    await own.getByLabel(`${company} API key`, { exact: true }).fill(key);
    await own.getByRole("button", { name: `Save and use ${option}`, exact: true }).click();
    await expect(own).toHaveAttribute("data-active", "true");
    await expect(own).toContainText(`The ${company} API key is saved in the system keychain.`);
    expect((await prefs(page)).readAloudEngine).toBe(id);
    expect(kept(home, id)).toBe(holds(key));
    if (id === "openrouter") {
      await expect(own.getByRole("combobox", { name: "Voice", exact: true })).toContainText("Cherry");
      await choose(page, "Voice model", "OpenAI: TTS-1");
    }
    await choose(page, "Voice", voice);

    // The preview speaks a sentence here in Settings.
    cloud.asked.length = 0;
    await section.getByRole("button", { name: "Play preview", exact: true }).click();
    await expect(section.getByRole("button", { name: "Stop preview", exact: true })).toBeVisible();
    await expect(section.getByRole("button", { name: "Play preview", exact: true })).toBeVisible(PLAYED);
    await expect.poll(() => section.getByRole("alert").allTextContents()).toEqual([]);
    expect(spoken().map(({ url }) => url.split("?")[0])).toEqual([path]);
    await leave(settings);

    // The reply goes there in two requests, the first sentence alone, and is played as it came.
    cloud.asked.length = 0;
    const heard = (await played(page)).length;
    await readReply(page);
    await expect(saidBy(bar)).toHaveText("Reading aloud");
    await expect(bar.locator("span[aria-hidden]")).toHaveText(/\w+/);
    await expect(bar).toHaveCount(0, PLAYED);
    const asked = spoken();
    expect(asked.map(({ url }) => url.split("?")[0])).toEqual([path, path]);
    const said = asked.map(({ body }) => JSON.parse(body.toString()) as Record<string, unknown>);
    expect(said.map((body) => body.text ?? body.input)).toEqual([FIRST, REST]);
    expect(id === "elevenlabs" ? asked[0].headers["xi-api-key"] : asked[0].headers.authorization).toBe(
      id === "elevenlabs" ? key : `Bearer ${key}`,
    );
    if (id === "xai") expect(said[0]).toMatchObject({ voice_id: "ara", output_format: { codec: "pcm" } });
    if (id === "elevenlabs") expect(asked[0].url).toContain("output_format=pcm_24000");
    if (id === "openrouter") expect(said[0]).toMatchObject({ model: "openai/tts-1", voice: "nova" });
    const sounds = (await played(page)).slice(heard);
    expect(sounds).toHaveLength(2);
    for (const { seconds, level } of sounds) {
      expect(seconds).toBeCloseTo(1.5, 1);
      expect(level).toBeGreaterThan(0.1);
    }
    // Reading it again costs nothing: the sound is still here.
    await readReply(page);
    await expect(saidBy(bar)).toHaveText("Reading aloud");
    await bar.getByRole("button", { name: "Stop reading" }).click();
    await expect(bar).toHaveCount(0);
    expect(spoken()).toHaveLength(2);
  }

  // A key the provider refuses is said in the bar, in the app's words.
  await openVoicePage(page);
  await choose(page, "Voice model", "Qwen: Audio");
  cloud.answers["/openrouter/api/v1/audio/speech"] = [401, { error: { message: "acme secret" } }];
  await leave(settings);
  await readReply(page);
  await expect(bar.getByRole("alert")).toContainText("OpenRouter rejected this API key.");
  await bar.getByRole("button", { name: "Dismiss" }).click();

  // The key goes away while its voice is chosen: Settings say it, and a reading leads there and sends nothing.
  await openVoicePage(page);
  const own = section.locator('[data-read-aloud="openrouter"]');
  await own.getByRole("button", { name: "Remove key", exact: true }).click();
  const missing = section.getByRole("alert").filter({ hasText: "There is no OpenRouter API key yet" });
  await expect(missing).toBeVisible();
  expect(kept(home, "openrouter")).toBe(nothing);
  await leave(settings);
  await expect(settings).toHaveCount(0);
  cloud.asked.length = 0;
  await readReply(page);
  await expect(missing).toBeInViewport();
  await expect(bar).toHaveCount(0);
  expect(cloud.asked).toEqual([]);
  // The app itself refuses too, whatever the page does.
  await expect(
    invoke(page, "read_aloud_speak", { reading: "x", engine: "openrouter", model: null, voice: null, text: "Hi." }),
  ).rejects.toThrow("Add your OpenRouter API key in Settings → Voice.");
  expect(cloud.asked).toEqual([]);

  // Off takes the button from the replies.
  await choose(page, "Read with", "Off");
  await leave(settings);
  const reply = page.getByTestId("chat").locator('[data-row="text"]');
  await reply.hover();
  await expect(reply.getByRole("button", { name: "Copy", exact: false }).first()).toBeVisible();
  await expect(reply.getByRole("button", { name: "Read aloud", exact: true })).toHaveCount(0);
  await openVoicePage(page);
  for (const id of ["xai", "elevenlabs"] as const) {
    await choose(page, "Read with", PROVIDERS[id].option);
    // The key is there from before, so using it is one press.
    const one = section.locator(`[data-read-aloud="${id}"]`);
    await expect(one.getByRole("button", { name: `Use ${PROVIDERS[id].option}`, exact: true })).toBeVisible();
    await one.getByRole("button", { name: "Remove key", exact: true }).click();
    await expect.poll(() => kept(home, id)).toBe(nothing);
  }
  expect((await prefs(page)).readAloudEngine).toBe("off");
  await quit();
  for (const { key } of Object.values(PROVIDERS)) expect(filesWith(home, key)).toEqual([]);
});

const FAMILIES = ["Kokoro", "Qwen3-TTS", "Piper", "Kitten TTS", "Pocket TTS"];

test("the local voices are listed with their license, and none on this device leads to them", async ({ launch }) => {
  const [home, tools] = [readingHome(), voiceTools()];
  // No network here: the stand-in for curl always fails.
  if (!win) tools.tool("curl", "echo 'curl: (6) Could not resolve host' >&2\nexit 6");
  const { page, quit } = await launch(home, { PATH: toolPath(tools.dir) });
  const settings = await openVoicePage(page);
  const section = settings.getByRole("region", { name: "Read aloud", exact: true });
  await choose(page, "Read with", "Local voice");
  const missing = section.getByText("There is no local voice yet. Download one below to read aloud with it.");
  await expect(missing).toHaveAttribute("role", "alert");
  const rows = section.getByRole("list", { name: "Local voices" }).getByRole("listitem");
  for (const family of FAMILIES) {
    const row = rows.filter({ hasText: family }).first();
    await expect(row).toContainText(/Apache-2\.0|MIT|CC BY 4\.0/);
    await expect(row).toContainText(/\d (MB|GB)/);
    await expect(row.getByRole("button", { name: /^Download / })).toBeVisible();
  }
  await expect(rows.filter({ hasText: "Piper" })).toContainText("recordings licensed for research only");
  await expect(section.getByRole("button", { name: "Use existing", exact: true })).toBeVisible();
  await leave(settings);
  await expect(settings).toHaveCount(0);
  await readReply(page);
  await expect(missing).toBeInViewport();
  await expect(barOf(page)).toHaveCount(0);
  if (!win) {
    // A download that fails says why in its row and can be started again; its voice is the one chosen now.
    const piper = rows.filter({ hasText: "Piper" });
    await piper.getByRole("button", { name: /^Download / }).click();
    await expect(piper.getByRole("alert")).toBeVisible();
    await expect(piper.getByRole("button", { name: /^(Download|Resume) / })).toBeVisible();
    await expect(piper).toContainText("In use, but not on this device");
    expect(await prefs(page)).toMatchObject({ readAloudChoices: { local: { model: "piper-lessac" } } });
  }
  await quit();
});

test("a sound output that hangs ends the reading with the reason, and the reply can be read again", async ({
  launch,
}) => {
  test.setTimeout(150_000);
  test.skip(win && !process.env.CI, "Credential Manager is the user's own, whatever the home.");
  const [home, tools, cloud] = [readingHome(FIRST), voiceTools(), await standIn()];
  Object.assign(cloud.answers, {
    "/xai/v1/tts": [200, samples(1.5)],
    "/xai/v1/tts/voices": [200, { voices: [{ voice_id: "eve", name: "Eve" }] }],
  });
  const { page, quit } = await launch(home, { ADE_VOICE_CLOUD: cloud.at, PATH: toolPath(tools.dir) });
  await listen(page);
  const settings = await openVoicePage(page);
  await choose(page, "Read with", "Grok TTS");
  const own = settings.locator('[data-read-aloud="xai"]');
  await own.getByLabel("xAI API key", { exact: true }).fill("xai-test-key");
  await own.getByRole("button", { name: "Save and use Grok TTS", exact: true }).click();
  await expect(own).toHaveAttribute("data-active", "true");
  await leave(settings);
  const bar = barOf(page);

  await hang(page, true);
  await readReply(page);
  await expect(bar.getByRole("status")).toHaveText("Reading aloud");
  // The app gives the sound 10 seconds to move.
  await expect(bar.getByRole("alert")).toContainText("The sound does not play. Check the sound output", {
    timeout: 20_000,
  });

  await hang(page, false);
  await readReply(page);
  await expect(bar.getByRole("status")).toHaveText("Reading aloud");
  await expect(bar).toHaveCount(0, PLAYED);
  await openVoicePage(page);
  await own.getByRole("button", { name: "Remove key", exact: true }).click();
  await expect.poll(() => kept(home, "xai")).toBe(nothing);
  await quit();
});

test("the word timing is fetched and deleted in the settings, and one that does not work leaves the estimate", async ({
  launch,
}) => {
  test.setTimeout(150_000);
  test.skip(win && !process.env.CI, "Credential Manager is the user's own, whatever the home.");
  const [home, tools, cloud] = [readingHome(MIXED), voiceTools(), await standIn()];
  if (!win) tools.tool("curl", "echo 'curl: (6) Could not resolve host' >&2\nexit 6");
  const model = join(home, ".agents", "models", "voices", "word-timing.gguf");
  const { page, quit } = await launch(home, { ADE_VOICE_CLOUD: cloud.at, PATH: toolPath(tools.dir) });
  await listen(page);
  await follow(page);
  const settings = await openVoicePage(page);
  const section = settings.getByRole("region", { name: "Read aloud", exact: true });
  const timing = section.getByRole("list", { name: "Word timing" });
  // The system's voices give the app no sound to look in.
  await expect(section.getByRole("button", { name: "Play preview", exact: true })).toBeVisible();
  await expect(timing).toHaveCount(0);
  await choose(page, "Read with", "Local voice");
  await expect(timing).toContainText(/CC BY-NC 4\.0\s*2\d\d MB/);
  await expect(timing).toContainText("for non-commercial use only");
  const download = timing.getByRole("button", { name: "Download Word timing", exact: true });
  await expect(download).toBeVisible();
  if (!win) {
    await download.click();
    await expect(timing.getByRole("alert")).toContainText("Could not resolve host");
    await expect(timing.getByRole("button", { name: /^(Download|Resume) Word timing$/ })).toBeVisible();
    // The provider of the test is asked with the system's own.
    rmSync(join(tools.dir, "curl"));
  }

  // Files of the right size with nothing in them: here, as far as the page knows, but it finds no words.
  const engine = join(dirname(model), ENGINE);
  mkdirSync(dirname(engine), { recursive: true });
  writeFileSync(engine, "no engine");
  writeFileSync(model, "");
  truncateSync(model, 205_171_744);
  await leave(settings);
  await expect(settings).toHaveCount(0);
  await openVoicePage(page);
  await expect(timing).toContainText("Installed");

  Object.assign(cloud.answers, {
    "/xai/v1/tts": [200, samples(4)],
    "/xai/v1/tts/voices": [200, { voices: [{ voice_id: "eve", name: "Eve" }] }],
  });
  await choose(page, "Read with", "Grok TTS");
  const own = section.locator('[data-read-aloud="xai"]');
  await own.getByLabel("xAI API key", { exact: true }).fill("xai-test-key");
  await own.getByRole("button", { name: "Save and use Grok TTS", exact: true }).click();
  await expect(own).toHaveAttribute("data-active", "true");
  await leave(settings);
  await marked(page);
  await readReply(page);
  await expect(saidBy(barOf(page))).toHaveText("Reading aloud");
  await expect(barOf(page)).toHaveCount(0, PLAYED);
  // Every word had its turn, in any alphabet.
  expect((await marked(page)).map(({ word }) => word)).toEqual(MIXED_WORDS);

  // The engine was not the published one, so it is gone and can be downloaded again without touching the model.
  await expect.poll(() => existsSync(engine)).toBe(false);
  await openVoicePage(page);
  await expect(timing.getByRole("button", { name: "Resume Word timing", exact: true })).toBeVisible();
  await timing.getByRole("button", { name: "Delete Word timing", exact: true }).click();
  expect(existsSync(model)).toBe(true);
  await timing.getByRole("button", { name: "Delete for good? Word timing", exact: true }).click();
  await expect(download).toBeVisible();
  expect(existsSync(model)).toBe(false);
  await own.getByRole("button", { name: "Remove key", exact: true }).click();
  await expect.poll(() => kept(home, "xai")).toBe(nothing);
  await quit();
});

// Opt-in: the network, and a folder with kokoro.gguf, the file of the list. Downloads about 150 MB.
const voices = process.env.ADE_E2E_VOICES;
if (voices)
  test("real local voices: one from a file the user has, one downloaded, read a reply", async ({ launch }) => {
    test.setTimeout(600_000);
    const [home, tools] = [readingHome(), voiceTools()];
    const { page, quit } = await launch(home, {
      PATH: toolPath(tools.dir),
      ADE_FAKE_PICKED_VOICE_MODEL: join(voices, "kokoro.gguf"),
    });
    await listen(page);
    const settings = await openVoicePage(page);
    const section = settings.getByRole("region", { name: "Read aloud", exact: true });
    const rows = section.getByRole("list", { name: "Local voices" }).getByRole("listitem");
    const read = async () => {
      const heard = (await played(page)).length;
      await readReply(page);
      await expect(saidBy(barOf(page))).toHaveText("Reading aloud", { timeout: 60_000 });
      await expect(barOf(page)).toHaveCount(0, { timeout: 60_000 });
      const sounds = (await played(page)).slice(heard);
      console.log(JSON.stringify(sounds));
      expect(sounds).toHaveLength(2);
      expect(sounds[0].seconds).toBeGreaterThan(0.8);
      expect(sounds[1].seconds).toBeGreaterThan(sounds[0].seconds);
      for (const { level } of sounds) expect(level).toBeGreaterThan(0.01);
    };
    await choose(page, "Read with", "Local voice");
    await section.getByRole("button", { name: "Use existing", exact: true }).click();
    const kokoro = rows.filter({ hasText: "Kokoro" });
    await expect(kokoro).toContainText("In use", { timeout: 60_000 });
    await expect(kokoro.locator("[data-model-state]")).toHaveAttribute("data-model-state", "installed", {
      timeout: 120_000,
    });
    await choose(page, "Voice", "Sky (US)");
    await leave(settings);
    await read();

    await openVoicePage(page);
    const small = rows.filter({ hasText: "Pocket TTS Small" });
    await small.getByRole("button", { name: /^Download / }).click();
    await expect(small.getByRole("button", { name: /^Use / })).toBeVisible({ timeout: 300_000 });
    await small.getByRole("button", { name: /^Use / }).click();
    await expect(small).toContainText("In use");
    // The one not in use goes with a second press.
    await kokoro.getByRole("button", { name: /^Delete / }).click();
    await kokoro.getByRole("button", { name: /^Delete for good\? / }).click();
    await expect(kokoro.getByRole("button", { name: /^Download / })).toBeVisible();
    const file = (name: string) => join(home, ".agents", "models", "voices", name);
    expect(existsSync(file("kokoro-82m.gguf"))).toBe(false);
    expect(readFileSync(file("pocket-tts-small.gguf")).subarray(0, 4).toString()).toBe("GGUF");
    await leave(settings);
    await read();

    // An engine damaged on the disk is told of, removed, and back after a download of the voice in use.
    await invoke(page, "voice_model_unload");
    rmSync(file(ENGINE));
    writeFileSync(file(ENGINE), "no engine");
    await openVoicePage(page);
    await expect(small).toContainText("In use");
    await section.getByRole("button", { name: "Play preview", exact: true }).click();
    await expect(section.getByRole("alert").filter({ hasText: "damaged" })).toContainText("Download the voice again");
    expect(existsSync(file(ENGINE))).toBe(false);
    await small.getByRole("button", { name: /^Resume / }).click();
    await expect(small).toContainText("In use", { timeout: 120_000 });
    await leave(settings);
    await read();
    await quit();
  });

if (voices)
  test("the real word timing marks each word as it is heard, and estimates the ones not in Latin letters", async ({
    launch,
  }) => {
    test.setTimeout(600_000);
    const [home, tools] = [readingHome(MIXED), voiceTools()];
    const { page, quit } = await launch(home, {
      PATH: toolPath(tools.dir),
      ADE_FAKE_PICKED_VOICE_MODEL: join(voices, "kokoro.gguf"),
    });
    await listen(page);
    await follow(page);
    const settings = await openVoicePage(page);
    const section = settings.getByRole("region", { name: "Read aloud", exact: true });
    await choose(page, "Read with", "Local voice");
    await section.getByRole("button", { name: "Use existing", exact: true }).click();
    const kokoro = section
      .getByRole("list", { name: "Local voices" })
      .getByRole("listitem")
      .filter({ hasText: "Kokoro" });
    await expect(kokoro.locator('[data-model-state="installed"]')).toBeVisible({ timeout: 120_000 });
    await leave(settings);
    const bar = barOf(page);
    const read = async () => {
      await marked(page);
      await readReply(page);
      await expect(saidBy(bar)).toHaveText("Reading aloud", { timeout: 60_000 });
      await expect(bar).toHaveCount(0, { timeout: 60_000 });
      const words = await marked(page);
      console.log(words.map(({ word, at }) => `${word} ${at.toFixed(2)}`).join(", "));
      return words;
    };
    const all = (words: Marked[]) => expect(words.map(({ word }) => word)).toEqual(MIXED_WORDS);
    const guessed = await read();
    all(guessed);

    await openVoicePage(page);
    const timing = section.getByRole("list", { name: "Word timing" });
    await timing.getByRole("button", { name: "Download Word timing", exact: true }).click();
    await expect(timing).toContainText(/Downloading \d+%/);
    await expect(timing).toContainText("Installed", { timeout: 300_000 });
    await leave(settings);
    // The same sound, kept from before: only the times of its words are new. The model's very first load on a computer
    // may outlast a reading, and times that come amid one move the mark.
    const moves = (words: Marked[]) => words.some(({ at }, index) => Math.abs(at - guessed[index]!.at) > 0.3);
    for (let tries = 0; tries < 6 && !moves(await read()); tries++);
    const found = await read();
    all(found);
    const moved = found.filter(({ at }, index) => Math.abs(at - guessed[index]!.at) > 0.1);
    expect(moved.length).toBeGreaterThan(2);

    // A click on a word goes on right where it is heard.
    await readReply(page);
    await expect(saidBy(bar)).toHaveText("Reading aloud");
    // In the second sound, before the word that is clicked; one short word alone may pass between two looks.
    await expect(bar.locator("span[aria-hidden]")).toHaveText(/^(設定|was|read|from|25)$/, { timeout: 20_000 });
    await marked(page);
    const place = await page.evaluate(() => {
      const chat = document.querySelector('[data-testid="chat"] [data-row="text"]')!;
      const walk = document.createTreeWalker(chat, NodeFilter.SHOW_TEXT);
      for (let node = walk.nextNode(); node; node = walk.nextNode()) {
        const at = (node as Text).data.indexOf("files");
        if (at < 0) continue;
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + 5);
        const { x, y, width, height } = range.getBoundingClientRect();
        return { x: x + width / 2, y: y + height / 2 };
      }
      return null;
    });
    await page.mouse.click(place!.x, place!.y);
    await expect(bar).toHaveCount(0, { timeout: 60_000 });
    const [first] = (await marked(page)).filter(({ word }) => word === "files");
    expect(Math.abs(first!.at - found.find(({ word }) => word === "files")!.at)).toBeLessThan(0.12);

    await openVoicePage(page);
    await timing.getByRole("button", { name: "Delete Word timing", exact: true }).click();
    await timing.getByRole("button", { name: "Delete for good? Word timing", exact: true }).click();
    await expect(timing.getByRole("button", { name: "Download Word timing", exact: true })).toBeVisible();
    const file = (name: string) => join(home, ".agents", "models", "voices", name);
    expect(existsSync(file("word-timing.gguf"))).toBe(false);
    expect(existsSync(file("kokoro-82m.gguf"))).toBe(true);
    await quit();
  });

// Linux reads with the system's voices only where Speech Dispatcher runs.
if (voices && process.platform !== "linux")
  test("a real voice of the system, silent, reads a reply and tells its words", async ({ launch }) => {
    const home = readingHome();
    const { page, quit } = await launch(home);
    type Heard = { voice?: string; volume: number; ended: number; words: string[] };
    await page.evaluate(() => {
      const heard: Heard[] = [];
      Object.assign(window, { __heard: heard });
      const speak = window.speechSynthesis.speak.bind(window.speechSynthesis);
      window.speechSynthesis.speak = (utterance) => {
        utterance.volume = 0;
        const one: Heard = { voice: utterance.voice?.name, volume: utterance.volume, ended: 0, words: [] };
        heard.push(one);
        utterance.addEventListener("boundary", ({ name, charIndex, charLength }) => {
          if (name === "word") one.words.push(utterance.text.slice(charIndex, charIndex + charLength));
        });
        utterance.addEventListener("end", () => one.ended++);
        speak(utterance);
      };
    });
    const settings = await openVoicePage(page);
    await settings.getByRole("combobox", { name: "System voice", exact: true }).click();
    const english = page.getByRole("option", { name: /\(en[-_]US\)/ }).first();
    const name = (await english.innerText()).replace(/ \(en[-_]US\)$/, "");
    await english.click();
    await leave(settings);
    await readReply(page);
    await expect(saidBy(barOf(page))).toHaveText("Reading aloud", { timeout: 20_000 });
    await expect(barOf(page)).toHaveCount(0, { timeout: 60_000 });
    const heard = await page.evaluate(() => (window as unknown as { __heard: Heard[] }).__heard);
    console.log(JSON.stringify(heard));
    expect(heard.length).toBeGreaterThan(0);
    for (const one of heard) expect(one).toMatchObject({ voice: name, volume: 0, ended: 1 });
    expect(heard.flatMap(({ words }) => words)).toContain("merge");
    await quit();
  });
