// The Voice page of Settings, raw audio recordings and read-aloud (plans/ade-t3-evidence/media.md: VS-02…VS-07 for
// CMD-20, SET-14 and SET-15; VO-09; RA-01…RA-06). Everything is made up. The engine is the fake of
// ADE_FAKE_DICTATION; the models are a few bytes in the test's own home; "curl" is a shell script in the folder of
// ADE_MEDIA_TOOLS that writes down what it was asked and fetches nothing (under the fake the app runs no other curl,
// so no test reaches the network); the voice that reads aloud is an object in the page that makes no sound. `/voice`
// is voice-command.e2e.ts, the mic button dictation.e2e.ts, `/voice settings` voice-settings.e2e.ts.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
import { addMenu, attached, fakeTools, removeFakeTools, storedBlobs } from "./media-fixtures";

test.afterEach(removeFakeTools);

const WORDS = "made-up words";
const PREFS_KEY = "agent.media.prefs.v1";
const session = (home: string, command: string[] = [process.env.ADE_APP!, "--fake-agent"]) => ({
  id: "voice",
  title: "Voice",
  cwd: home,
  updated: 1,
  command,
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const agents = (home: string) => join(home, ".agents");
const modelFile = (home: string, name: string) => join(agents(home), "models", name);
const settingsFile = (home: string) => join(agents(home), "settings.json");
const settingsOf = (home: string): Record<string, unknown> => JSON.parse(readFileSync(settingsFile(home), "utf8"));

/** Puts made-up files into the models folder of `home`: the page tells a model by its file's name alone. */
function seedModels(home: string, files: Record<string, string>) {
  mkdirSync(join(agents(home), "models"), { recursive: true });
  for (const [name, content] of Object.entries(files)) writeFileSync(modelFile(home, name), content);
}

function seedSettings(home: string, settings: Record<string, unknown>) {
  mkdirSync(agents(home), { recursive: true });
  writeFileSync(settingsFile(home), JSON.stringify(settings));
}

/** Opens Settings at its Voice page, as its place in the list of pages does. */
async function openVoicePage(page: Page) {
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "voice");
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  const pages = settings.getByRole("navigation", { name: "Settings pages" });
  await pages.getByRole("button", { name: "Voice", exact: true }).click();
  await expect(settings.locator("[data-voice-settings]")).toBeVisible();
  return settings;
}

/** The names of a row's buttons, as a screen reader says them. */
const buttonsOf = (row: Locator) =>
  row.getByRole("button").evaluateAll((buttons) => buttons.map((button) => button.getAttribute("aria-label")));

const savedPrefs = (page: Page) =>
  page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? "null") as Record<string, unknown> | null, PREFS_KEY);

test("the Voice page lists this home's models, and the one chosen there is the CLI's voice_model", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  seedSettings(home, { theme: "dark", voice_model: "tiny", voice_language: "pl" });
  seedModels(home, {
    "ggml-tiny.bin": "made-up tiny",
    "ggml-base.en.bin": "made-up base",
    "ggml-my-own.bin": "made-up",
    "ggml-small.bin.part": "half",
    "ggml-silero-v5.1.2.bin": "not a whisper model",
  });
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  const settings = await openVoicePage(page);
  const whisper = settings.getByRole("region", { name: "Whisper", exact: true });
  const models = whisper.getByRole("list", { name: "Whisper models" });
  const row = (name: string) => models.getByRole("listitem", { name, exact: true });
  const state = (name: string) => row(name).locator("[data-model-state]");
  const button = (name: string, label: string) =>
    row(name).getByRole("button", { name: `${label} ${name}`, exact: true });
  const inUse = whisper.locator("p", { hasText: "Model in use:" });
  const names = () =>
    models.getByRole("listitem").evaluateAll((rows) => rows.map((item) => item.getAttribute("aria-label")));

  // The CLI's list in its order, then what the folder holds besides. The voice-activity model of the CLI's video
  // tool lives in the same folder and is no whisper model.
  await expect(models.getByRole("listitem")).toHaveCount(33);
  expect((await names()).slice(0, 2)).toEqual(["large-v3-turbo-q5_0", "large-v3-turbo-q8_0"]);
  expect((await names()).at(-1)).toBe("my-own");
  await expect(row("silero-v5.1.2")).toHaveCount(0);

  await expect(inUse).toHaveText("Model in use: tiny");
  await expect(state("tiny")).toHaveText("In use");
  // The model in use is never deleted: another is picked first, as in the CLI.
  expect(await buttonsOf(row("tiny"))).toEqual([]);
  await expect(row("tiny").getByRole("img", { name: "Speed 5 of 5, accuracy 1 of 5" })).toBeVisible();
  await expect(row("tiny")).toContainText("77 MB");
  await expect(state("base.en")).toHaveText("Installed");
  await expect(row("base.en")).toContainText("English only");
  expect(await buttonsOf(row("base.en"))).toEqual(["Use base.en", "Delete base.en"]);
  await expect(state("small")).toHaveText("Paused at 0% · 0 of 487 MB");
  expect(await buttonsOf(row("small"))).toEqual(["Resume small", "Delete small"]);
  // A model the list does not know has no marks and cannot be fetched, but it can be used.
  await expect(state("my-own")).toHaveText("Installed");
  await expect(row("my-own").getByRole("img")).toHaveCount(0);
  expect(await buttonsOf(row("my-own"))).toEqual(["Use my-own", "Delete my-own"]);
  await expect(state("large-v3")).toHaveCount(0);
  expect(await buttonsOf(row("large-v3"))).toEqual(["Download large-v3"]);

  // An English-only model with another language chosen: the CLI's warning, and both land in its settings.
  const language = whisper.getByRole("combobox", { name: "Language" });
  await expect(language).toContainText("Polish");
  const note = whisper.getByRole("status").filter({ hasText: "hears English only" });
  await expect(note).toHaveCount(0);
  await button("base.en", "Use").click();
  await expect(inUse).toHaveText("Model in use: base.en");
  await expect(note).toHaveText("base.en hears English only, so Voice language pl does not apply.");
  expect(settingsOf(home)).toEqual({ theme: "dark", voice_model: "base.en", voice_language: "pl" });
  await language.click();
  await page.getByRole("option", { name: "English", exact: true }).click();
  await expect(language).toContainText("English");
  await expect(note).toHaveCount(0);
  expect(settingsOf(home)).toEqual({ theme: "dark", voice_model: "base.en", voice_language: "en" });

  // tiny is no longer in use, so it can go; a model takes minutes to fetch again, so only the second press deletes.
  await button("tiny", "Delete").click();
  await expect(button("tiny", "Delete for good?")).toBeVisible();
  expect(existsSync(modelFile(home, "ggml-tiny.bin"))).toBe(true);
  await button("tiny", "Delete for good?").click();
  await expect(button("tiny", "Download")).toBeVisible();
  expect(existsSync(modelFile(home, "ggml-tiny.bin"))).toBe(false);
  // What a cut download left goes the same way.
  await button("small", "Delete").click();
  await button("small", "Delete for good?").click();
  await expect(state("small")).toHaveCount(0);
  expect(existsSync(modelFile(home, "ggml-small.bin.part"))).toBe(false);

  // A model that went away behind the page is not chosen: /voice would point at nothing.
  rmSync(modelFile(home, "ggml-my-own.bin"));
  await button("my-own", "Use").click();
  await expect(settings.locator("[data-voice-settings] > [role=alert]")).toHaveText(
    "my-own is not on this device yet. Download it first.",
  );
  await expect(inUse).toHaveText("Model in use: base.en");
  expect(settingsOf(home).voice_model).toBe("base.en");

  // Every word of the search must be in the name.
  const find = whisper.getByLabel("Find a model");
  await find.fill("small q5");
  await expect.poll(names).toEqual(["small-q5_1", "small.en-q5_1"]);
  await find.fill("no such model");
  await expect(models.getByRole("listitem")).toHaveCount(0);
  await expect(whisper.getByText("No matching models.")).toBeVisible();
  await quit();
});

const MODEL = "tiny-q5_1";
const MODEL_URL = `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-${MODEL}.bin`;
/** What every transfer is asked: https only, also after a redirect, and an end to a dead connection. */
const ALWAYS =
  "--fail --location --silent --show-error --proto =https --proto-redir =https --connect-timeout 30 --speed-limit 1 --speed-time 60";
/** A `curl` that fetches nothing: it writes down what it was asked, then does what the file `mode` beside it says. */
const CURL = `dir="$(dirname "$0")"
echo "$*" >> "$dir/curl-asked"
out=
while [ $# -gt 0 ]; do
  case "$1" in
    --output) out=$2; shift ;;
  esac
  shift
done
case "$(cat "$dir/mode" 2>/dev/null)" in
  cut) printf hello >> "$out"; echo "curl: (18) transfer closed with 41 bytes remaining" >&2; exit 18 ;;
  hang) echo $$ > "$dir/curl.pid"; exec sleep 120 ;;
  *) printf 'not the model' > "$out" ;;
esac
`;

function runs(pid: number) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

test("a model is fetched by curl alone: a cut transfer keeps its part, a cancel removes it, wrong bytes never land", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fake curl is a sh script");
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS, ADE_MEDIA_TOOLS: tools.dir });
  const settings = await openVoicePage(page);
  const whisper = settings.getByRole("region", { name: "Whisper", exact: true });
  const row = whisper.getByRole("listitem", { name: MODEL, exact: true });
  const state = row.locator("[data-model-state]");
  const button = (label: string) => row.getByRole("button", { name: `${label} ${MODEL}`, exact: true });
  const refused = settings.locator("[data-voice-settings] > [role=alert]");
  const part = modelFile(home, `ggml-${MODEL}.bin.part`);
  const asked = () => {
    const log = join(tools.dir, "curl-asked");
    return existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : [];
  };

  // Without a curl in the test's folder nothing is fetched, whatever this machine has installed.
  await button("Download").click();
  await expect(refused).toHaveText("Downloading a model needs curl, and this device has none.");
  expect(existsSync(part)).toBe(false);

  // A transfer that is cut says why in its row and keeps what arrived for the next try.
  tools.tool("curl", CURL);
  tools.file("mode", "cut");
  await button("Download").click();
  await expect(row.getByRole("alert")).toHaveText(
    `The download of ${MODEL} stopped: (18) transfer closed with 41 bytes remaining. Download it again to go on from where it stopped.`,
  );
  await expect(refused).toHaveCount(0);
  await expect(state).toHaveText("Paused at 0% · 0 of 32 MB");
  expect(await buttonsOf(row)).toEqual([`Resume ${MODEL}`, `Delete ${MODEL}`]);
  expect(readFileSync(part, "utf8")).toBe("hello");
  const first = `${ALWAYS} --output ${part} ${MODEL_URL}`;
  expect(asked()).toEqual([first]);

  // The next try goes on from the part. While it runs the row says so and offers only to cancel it.
  tools.file("mode", "hang");
  await button("Resume").click();
  await expect(state).toHaveText("Downloading 0% · 0 of 32 MB");
  await expect(row.getByRole("alert")).toHaveCount(0);
  await expect.poll(asked).toEqual([first, `${ALWAYS} --continue-at 5 --output ${part} ${MODEL_URL}`]);
  expect(await buttonsOf(row)).toEqual([`Cancel ${MODEL}`]);
  await expect.poll(() => existsSync(join(tools.dir, "curl.pid"))).toBe(true);
  const pid = Number(readFileSync(join(tools.dir, "curl.pid"), "utf8"));
  expect(runs(pid)).toBe(true);
  // What is on its way is neither deleted nor fetched a second time.
  await expect(invoke(page, "voice_model_delete", { name: MODEL })).rejects.toThrow(
    /is being downloaded\. Cancel the download first\./,
  );
  await invoke(page, "voice_model_download", { name: MODEL });

  // A cancel ends the transfer and removes its part; it is what the user asked for, so the row shows no problem.
  await button("Cancel").click();
  await expect(button("Download")).toBeVisible();
  await expect(state).toHaveCount(0);
  await expect(row.getByRole("alert")).toHaveCount(0);
  expect(existsSync(part)).toBe(false);
  await expect.poll(() => runs(pid)).toBe(false);
  expect(asked()).toHaveLength(2);

  // Bytes that are not the published model are deleted: nothing but the model itself ever takes its place.
  tools.file("mode", "");
  await button("Download").click();
  await expect(row.getByRole("alert")).toHaveText(
    `The download of ${MODEL} does not match its published size and SHA-256, so it was deleted.`,
  );
  await expect(button("Download")).toBeVisible();
  expect(existsSync(part)).toBe(false);
  expect(existsSync(modelFile(home, `ggml-${MODEL}.bin`))).toBe(false);
  expect(asked()).toEqual([first, expect.stringContaining("--continue-at 5"), first]);
  // No download ended with the model, so the model in use is the one it was.
  await expect(whisper.locator("p", { hasText: "Model in use:" })).toHaveText("Model in use: large-v3-turbo-q5_0");
  expect(existsSync(settingsFile(home)) ? settingsOf(home) : {}).not.toHaveProperty("voice_model");
  await quit();
});

test("the engine, the read-aloud speed and code skipping are this device's own choices, and they stay", async ({
  launch,
}) => {
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS, ADE_MEDIA_TOOLS: tools.dir });
  let settings = await openVoicePage(page);
  const voice = () => settings.getByRole("region", { name: "Voice input", exact: true });
  const reading = () => settings.getByRole("region", { name: "Read aloud", exact: true });

  // Under the fake the one engine is the test's: nothing asks the system about a microphone.
  await expect(voice().getByRole("list", { name: "Voice engines" }).getByRole("listitem")).toHaveText([
    "Test voice — Ready. Shows the words while you speak.",
  ]);
  await expect(voice().getByText("Audio recordings:")).toHaveCount(0);
  const engine = voice().getByRole("combobox", { name: "Engine" });
  await expect(engine).toContainText("Automatic (Test voice)");
  await engine.click();
  await expect(page.getByRole("option")).toHaveText(["Automatic (Test voice)", "Test voice"]);
  await page.getByRole("option", { name: "Test voice", exact: true }).click();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ voiceEngine: "fake" });

  // The pages of System Settings are a Mac's; the fake writes down what the app would have opened.
  const mac = process.platform === "darwin";
  await expect(voice().getByRole("button", { name: "Open Microphone settings" })).toHaveCount(mac ? 1 : 0);
  await expect(voice().getByRole("button", { name: "Open Speech Recognition settings" })).toHaveCount(mac ? 1 : 0);
  if (mac) {
    await voice().getByRole("button", { name: "Open Microphone settings" }).click();
    await voice().getByRole("button", { name: "Open Speech Recognition settings" }).click();
    await expect
      .poll(() => tools.opened())
      .toEqual(
        ["Microphone", "SpeechRecognition"].map(
          (pane) => `x-apple.systempreferences:com.apple.preference.security?Privacy_${pane}`,
        ),
      );
  }

  const speed = reading().getByRole("combobox", { name: "Speed" });
  await expect(speed).toContainText("1×");
  await speed.click();
  await expect(page.getByRole("option")).toHaveText(["0.75×", "1×", "1.25×", "1.5×"]);
  await page.getByRole("option", { name: "1.5×", exact: true }).click();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ readAloudRate: 1.5 });
  const skip = reading().getByRole("switch", { name: "Skip code blocks" });
  await expect(skip).toBeChecked();
  await skip.click();
  await expect(skip).not.toBeChecked();
  await expect.poll(() => savedPrefs(page)).toEqual({ voiceEngine: "fake", readAloudRate: 1.5, skipCodeBlocks: false });

  // Closed and opened again, the page shows what was chosen.
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(settings).toHaveCount(0);
  settings = await openVoicePage(page);
  await expect(voice().getByRole("combobox", { name: "Engine" })).toContainText("Test voice");
  await expect(voice().getByRole("combobox", { name: "Engine" })).not.toContainText("Automatic");
  await expect(reading().getByRole("combobox", { name: "Speed" })).toContainText("1.5×");
  await expect(reading().getByRole("switch", { name: "Skip code blocks" })).not.toBeChecked();
  await settings.getByRole("button", { name: "Done", exact: true }).click();

  // The engine chosen by name hears as the automatic choice did.
  await page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
  await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Message", exact: true })).toHaveValue(WORDS);
  await quit();
});

test("the voice commands answer for the test's home and refuse what is not a language, a model or a download", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const kept = { theme: "dark", voice_model: "tiny", voice_language: "pt-BR" };
  seedSettings(home, kept);
  seedModels(home, { "ggml-tiny.bin": "made-up tiny", "ggml-base.bin": "made-up base" });
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "voice");
  type Model = { name: string; state: string };
  type Status = { engine: string | null; model: string; language: string; models: Model[] };

  const status = (await invoke(page, "voice_status")) as Status;
  expect(status).toMatchObject({
    engines: [{ id: "fake", label: "Test voice", available: true, live: true, reason: null }],
    engine: "fake",
    recorder: null,
    model: "tiny",
    language: "pt-BR",
  });
  expect(await invoke(page, "dictation_available")).toBe(true);
  expect(status.models).toHaveLength(32);
  expect(status.models.find((model) => model.name === "tiny")).toEqual({
    name: "tiny",
    bytes: 77_691_713,
    speed: 5,
    accuracy: 1,
    known: true,
    state: "installed",
    received: 0,
    problem: null,
  });
  expect(status.models.filter((model) => model.state === "installed").map((model) => model.name)).toEqual([
    "base",
    "tiny",
  ]);

  const set = (change: { language?: string; model?: string }) =>
    invoke(page, "voice_settings_set", { language: null, model: null, ...change });
  await expect(set({ language: "../x" })).rejects.toThrow(/is not a language code such as en, pl or auto\./);
  await expect(set({ language: "" })).rejects.toThrow(/is not a language code/);
  await expect(set({ model: "../../settings" })).rejects.toThrow(/is not a model's name\./);
  await expect(set({ model: "small" })).rejects.toThrow(/small is not on this device yet\. Download it first\./);
  // A refusal writes nothing, also not the half of the change that was fine.
  await expect(set({ language: "de", model: "small" })).rejects.toThrow(/not on this device yet/);
  expect(settingsOf(home)).toEqual(kept);
  expect(await set({ language: "de", model: "base" })).toMatchObject({ model: "base", language: "de" });
  expect(settingsOf(home)).toEqual({ theme: "dark", voice_model: "base", voice_language: "de" });

  const remove = (name: string) => invoke(page, "voice_model_delete", { name });
  await expect(remove("base")).rejects.toThrow(/base is in use\. Pick another model first\./);
  await expect(remove("../tiny")).rejects.toThrow(/is not a model's name\./);
  expect(existsSync(modelFile(home, "ggml-tiny.bin"))).toBe(true);
  expect(await remove("tiny")).toMatchObject({ model: "base" });
  expect(existsSync(modelFile(home, "ggml-tiny.bin"))).toBe(false);
  expect(existsSync(modelFile(home, "ggml-base.bin"))).toBe(true);
  // Deleting what is gone is no error: the page may be a moment behind.
  await remove("tiny");

  const fetch = (name: string) => invoke(page, "voice_model_download", { name });
  await expect(fetch("my-own")).rejects.toThrow(/my-own is not a model Agent can download\./);
  // The test gave the app no folder of tools, so there is no curl: under the fake it never runs the machine's own.
  await expect(fetch("tiny")).rejects.toThrow(/Downloading a model needs curl, and this device has none\./);
  // What is here already is not fetched again, and cancelling what does not run changes nothing.
  expect(await fetch("base")).toMatchObject({ model: "base" });
  expect(await invoke(page, "voice_model_cancel", { name: "tiny" })).toMatchObject({ model: "base" });
  expect(existsSync(modelFile(home, "ggml-tiny.bin.part"))).toBe(false);
  await quit();
});

test("Record audio attaches a WAV named by its time, Discard attaches nothing, and it waits for dictation to end", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const dialog = page.getByRole("dialog", { name: "Record audio" });
  const face = dialog.getByRole("group", { name: "Audio recording" });
  await draft.fill("Keep this");

  // Nothing records before Start is pressed.
  await addMenu(page, "Record audio");
  await expect(dialog.getByRole("button", { name: "Start recording" })).toBeEnabled();
  await expect(face).toHaveCount(0);
  await dialog.getByRole("button", { name: "Start recording" }).click();
  await expect(face.getByRole("status")).toHaveText("Recording…");
  await dialog.getByRole("button", { name: "Discard" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(attached(page, /.+/)).toHaveCount(0);
  expect(storedBlobs(home, ".wav")).toEqual([]);

  await addMenu(page, "Record audio");
  await dialog.getByRole("button", { name: "Start recording" }).click();
  await expect(face.getByRole("status")).toHaveText("Recording…");
  await dialog.getByRole("button", { name: "Stop and attach" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(1);
  // The recording is a file beside the draft, not words in it.
  await expect(draft).toHaveValue("Keep this");
  await expect
    .poll(() => storedBlobs(home, ".wav").map((path) => readFileSync(path).subarray(0, 12).toString("latin1")))
    .toEqual([expect.stringMatching(/^RIFF.{4}WAVE$/s)]);

  // One microphone: while the composer dictates, the dialog says so and starts nothing.
  await page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
  await addMenu(page, "Record audio");
  await expect(dialog.getByRole("status").filter({ hasText: "Voice input is recording" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Start recording" })).toBeDisabled();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  // Closing the dialog did not end the dictation it waited for.
  await expect(page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
  await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
  await expect(draft).toHaveValue(`Keep this ${WORDS}`);
  await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(1);
  await quit();
});

const REPLY = [
  "## Result",
  "",
  "The build passes now.",
  "",
  "```sh",
  "cargo build",
  "```",
  "",
  "Run it again tomorrow.",
].join("\n");
const SPOKEN = "Result\n\nThe build passes now.\n\nRun it again tomorrow.";
const CODE_ONLY = "```sh\ncargo build\n```";

type Said = { text: string; rate: number };
type FakeVoice = {
  spoken: Said[];
  paused: boolean;
  cancels: number;
  word(index: number, length: number): void;
  end(): void;
};

/** Replaces the window's synthesizer with one that makes no sound: it notes what it is asked to say, and a test tells
 * it when a word is reached and when the utterance ends. Installed before anything is read. */
async function installFakeVoice(page: Page) {
  await page.evaluate(() => {
    type Utterance = {
      text: string;
      rate: number;
      onstart?: () => void;
      onboundary?: (event: { name: string; charIndex: number; charLength: number }) => void;
      onend?: () => void;
    };
    let current: Utterance | null = null;
    const fake = {
      spoken: [] as { text: string; rate: number }[],
      paused: false,
      cancels: 0,
      word(index: number, length: number) {
        current?.onboundary?.({ name: "word", charIndex: index, charLength: length });
      },
      end() {
        const ended = current;
        current = null;
        ended?.onend?.();
      },
    };
    Object.defineProperty(window, "SpeechSynthesisUtterance", {
      configurable: true,
      value: class {
        rate = 1;
        constructor(public text: string) {}
      },
    });
    Object.defineProperty(window, "speechSynthesis", {
      configurable: true,
      value: {
        speak(utterance: Utterance) {
          current = utterance;
          fake.spoken.push({ text: utterance.text, rate: utterance.rate });
          queueMicrotask(() => utterance.onstart?.());
        },
        cancel() {
          fake.cancels += 1;
          current = null;
        },
        pause() {
          fake.paused = true;
        },
        resume() {
          fake.paused = false;
        },
      },
    });
    Object.assign(window, { __fakeVoice: fake });
  });
}

/** What the fake voice was asked so far. */
const voiceOf = (page: Page) =>
  page.evaluate(() => {
    const fake = (window as unknown as { __fakeVoice: FakeVoice }).__fakeVoice;
    return { spoken: fake.spoken, paused: fake.paused, cancels: fake.cancels };
  });
/** The fake voice reaches the word at `index` of what it says. */
const reachWord = (page: Page, index: number, length: number) =>
  page.evaluate(([at, size]) => (window as unknown as { __fakeVoice: FakeVoice }).__fakeVoice.word(at, size), [
    index,
    length,
  ] as const);
/** The fake voice reaches the end of what it says. */
const endVoice = (page: Page) =>
  page.evaluate(() => (window as unknown as { __fakeVoice: FakeVoice }).__fakeVoice.end());

test("a reply is read aloud without its code, with pause, speed and stop in the bar above the composer", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, [])]);
  seedSession(
    home,
    "voice",
    records([
      { type: "user", text: "Fix the build", attachments: [] },
      { type: "agent_text", text: REPLY },
      { type: "user", text: "Show the command", attachments: [] },
      { type: "agent_text", text: CODE_ONLY },
    ]),
  );
  const { page, quit } = await launch(home);
  const replies = page.getByTestId("chat").locator('[data-row="text"]');
  await expect(replies).toHaveCount(2);
  await installFakeVoice(page);
  const bar = page.getByRole("toolbar", { name: "Read aloud" });
  const reply = replies.first();
  const said = async () => (await voiceOf(page)).spoken;

  // A reply that is code alone has nothing to say while code is skipped: no voice starts and the row says why.
  await replies.last().hover();
  await replies.last().getByRole("button", { name: "Read aloud" }).click();
  await expect(replies.last().getByRole("status").filter({ hasText: "Nothing to read here." })).toHaveText(
    "Nothing to read here.",
  );
  await expect(bar).toHaveCount(0);
  expect(await said()).toEqual([]);

  await reply.hover();
  await reply.getByRole("button", { name: "Read aloud" }).click();
  await expect(bar.getByRole("status")).toHaveText("Reading aloud");
  // The Markdown is spoken as prose: no heading marks, and the code block is left out.
  expect(await said()).toEqual([{ text: SPOKEN, rate: 1 }]);
  await expect(reply.getByRole("button", { name: "Stop reading", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  // The word the voice has reached is the bar's caption.
  await reachWord(page, 8, 3);
  await expect(bar.locator("span[aria-hidden]")).toHaveText("The");

  await bar.getByRole("button", { name: "Pause reading" }).click();
  await expect(bar.getByRole("status")).toHaveText("Paused");
  expect((await voiceOf(page)).paused).toBe(true);
  await expect(reply.getByRole("button", { name: "Resume reading" })).toBeVisible();
  await bar.getByRole("button", { name: "Resume reading" }).click();
  await expect(bar.getByRole("status")).toHaveText("Reading aloud");
  expect((await voiceOf(page)).paused).toBe(false);

  // A new speed starts again from the word that was reached, and it is kept for the next reading.
  await bar.getByRole("combobox", { name: "Read-aloud speed" }).selectOption("1.5");
  await expect.poll(said).toEqual([
    { text: SPOKEN, rate: 1 },
    { text: SPOKEN.slice(8), rate: 1.5 },
  ]);
  await expect.poll(() => savedPrefs(page)).toMatchObject({ readAloudRate: 1.5 });
  await bar.getByRole("checkbox", { name: "Skip code" }).uncheck();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ skipCodeBlocks: false });

  // The voice reaching the end closes the bar and gives the reply its button back.
  await endVoice(page);
  await expect(bar).toHaveCount(0);
  await expect(reply.getByRole("button", { name: "Read aloud" })).toHaveAttribute("aria-pressed", "false");

  // With code no longer skipped the block is read too, at the speed that was chosen; Stop ends it at once.
  await reply.getByRole("button", { name: "Read aloud" }).click();
  await expect(bar.getByRole("status")).toHaveText("Reading aloud");
  expect((await said()).at(-1)).toEqual({
    text: "Result\n\nThe build passes now.\n\ncargo build\n\nRun it again tomorrow.",
    rate: 1.5,
  });
  const { cancels } = await voiceOf(page);
  await bar.getByRole("button", { name: "Stop reading" }).click();
  await expect(bar).toHaveCount(0);
  expect((await voiceOf(page)).cancels).toBe(cancels + 1);
  // Nothing of this changed the thread.
  await expect(replies).toHaveCount(2);
  await quit();
});
