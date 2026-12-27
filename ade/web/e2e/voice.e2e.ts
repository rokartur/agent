// The Voice page of Settings, raw audio recordings and read-aloud (plans/ade-t3-evidence/media.md: VS-02…VS-07 for
// CMD-20, SET-14 and SET-15; VO-09; RA-01…RA-06). Everything is made up. The engine is the fake of
// ADE_FAKE_DICTATION; the models are a few bytes in the test's own home; "curl" is a shell script in the folder of
// ADE_MEDIA_TOOLS that writes down what it was asked and fetches nothing (under the fake the app runs no other curl,
// so no test reaches the network); the voice that reads aloud is an object in the page that makes no sound. `/voice`
// is voice-command.e2e.ts, the mic button dictation.e2e.ts, `/voice settings` voice-settings.e2e.ts.
import { createHash } from "node:crypto";
import { constants, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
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
  const whisper = settings.getByRole("region", { name: "Local models", exact: true });
  const models = whisper.getByRole("list", { name: "Local models" });
  const row = (name: string) => models.getByRole("listitem", { name, exact: true });
  const state = (name: string) => row(name).locator("[data-model-state]");
  const button = (name: string, label: string) =>
    row(name).getByRole("button", { name: `${label} ${name}`, exact: true });
  const inUse = whisper.locator("p", { hasText: "Model in use:" });
  const names = () =>
    models.getByRole("listitem").evaluateAll((rows) => rows.map((item) => item.getAttribute("aria-label")));

  // The CLI's list in its order, the models this app runs itself, then what the folder holds besides. The voice-activity model of the CLI's video
  // tool lives in the same folder and is no whisper model.
  await expect(models.getByRole("listitem")).toHaveCount(55);
  expect((await names()).slice(0, 2)).toEqual(["large-v3-turbo-q5_0", "large-v3-turbo-q8_0"]);
  expect((await names()).at(-1)).toBe("my-own");
  await expect(row("silero-v5.1.2")).toHaveCount(0);

  await expect(inUse).toHaveText("Model in use: tiny");
  await expect(state("tiny")).toHaveText("In use");
  // The model in use is never deleted: another is picked first, as in the CLI.
  expect(await buttonsOf(row("tiny"))).toEqual([]);
  const filter = whisper.getByLabel("Find a model");
  await filter.press("ArrowDown");
  await expect(row("large-v3-turbo-q5_0")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(row("large-v3-turbo-q8_0")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(row("large-v3-turbo-q5_0")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(filter).toBeFocused();
  await row("tiny").press("Control+d");
  await expect(whisper.getByText("In use: pick another model first")).toBeVisible();
  expect(existsSync(modelFile(home, "ggml-tiny.bin"))).toBe(true);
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
  const language = whisper.getByRole("combobox", { name: "Language", exact: true });
  await expect(language).toContainText("Polish");
  const note = whisper.getByRole("status").filter({ hasText: "hears English only" });
  await expect(note).toHaveCount(0);
  const translate = whisper.getByRole("switch", { name: "Translate to English" });
  await expect(translate).not.toBeChecked();
  await translate.click();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ speechTranslateToEnglish: true });
  await row("base.en").press("Enter");
  await expect(inUse).toHaveText("Model in use: base.en");
  await expect(note).toHaveText("base.en hears English only, so Voice language pl does not apply.");
  expect(settingsOf(home)).toEqual({ theme: "dark", voice_model: "base.en", voice_language: "pl" });
  await expect(translate).toBeDisabled();
  await expect(translate).not.toBeChecked();
  await language.click();
  await expect(page.getByRole("option", { name: "German", exact: true })).toBeDisabled();
  await page.getByRole("option", { name: "English", exact: true }).click();
  await expect(language).toContainText("English");
  // The closing popup restores focus asynchronously. Start the keyboard gesture once it has returned.
  await page.getByRole("option", { name: "German", exact: true, includeHidden: true }).waitFor({ state: "hidden" });
  await expect(language).toBeFocused();
  await expect(note).toHaveCount(0);
  expect(settingsOf(home)).toEqual({ theme: "dark", voice_model: "base.en", voice_language: "en" });

  // tiny is no longer in use, so it can go; a model takes minutes to fetch again, so only the second press deletes.
  await row("tiny").scrollIntoViewIfNeeded();
  await row("tiny").focus();
  await expect(row("tiny")).toBeFocused();
  await row("tiny").press("Control+d");
  await expect(button("tiny", "Delete for good?")).toBeVisible();
  expect(existsSync(modelFile(home, "ggml-tiny.bin"))).toBe(true);
  await row("tiny").press("Escape");
  await expect(button("tiny", "Delete")).toBeVisible();
  await row("tiny").press("Control+d");
  await expect(button("tiny", "Delete for good?")).toBeVisible();
  await expect(row("tiny")).toBeFocused();
  await page.keyboard.press("Control+d");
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
  const whisper = settings.getByRole("region", { name: "Local models", exact: true });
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
  await row.press("Enter");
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
  await row.press("Enter");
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
  await row.press("Control+d");
  await expect(whisper.getByText(`Press Ctrl+D again to cancel the download of ${MODEL}.`)).toBeVisible();
  expect(runs(pid)).toBe(true);
  await row.press("Control+d");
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
  const engine = voice().getByRole("combobox", { name: "Transcribe with" });
  await expect(engine).toContainText("Automatic (Test voice)");
  await engine.click();
  await expect(page.getByRole("option")).toHaveText(["Automatic (Test voice)", "Test voice", "Off"]);
  await page.getByRole("option", { name: "Test voice", exact: true }).click();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ voiceEngine: "fake" });

  const shortcut = settings.getByRole("combobox", { name: "Dictation shortcut" });
  await expect(shortcut).toContainText("Auto");
  await shortcut.click();
  await page.getByRole("option", { name: "Hold", exact: true }).click();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ voiceShortcutMode: "hold" });
  const effect = settings.getByRole("combobox", { name: "Recording effect" });
  await expect(effect).toContainText("Characters");
  await effect.click();
  await page.getByRole("option", { name: "Dots", exact: true }).click();
  await expect.poll(() => savedPrefs(page)).toMatchObject({ voiceLook: "dots" });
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
  await expect
    .poll(() => savedPrefs(page))
    .toEqual({
      speechAcceleration: "auto",
      speechModelUnloadTimeout: "min_15",
      speechStreaming: true,
      rawAudio: false,
      speechTranslateToEnglish: false,
      voiceShortcutMode: "hold",
      voiceLook: "dots",
      voiceEngine: "fake",
      voiceMicrophones: [],
      readAloudRate: 1.5,
      skipCodeBlocks: false,
    });

  // Closed and opened again, the page shows what was chosen.
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(settings).toHaveCount(0);
  settings = await openVoicePage(page);
  await expect(voice().getByRole("combobox", { name: "Transcribe with" })).toContainText("Test voice");
  await expect(voice().getByRole("combobox", { name: "Transcribe with" })).not.toContainText("Automatic");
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
    engines: [{ id: "fake", label: "Test voice", available: true, live: true, reason: null, kind: "local" }],
    engine: "fake",
    recorder: null,
    model: "tiny",
    language: "pt-BR",
  });
  expect(await invoke(page, "dictation_available")).toBe(true);
  expect(status.models).toHaveLength(54);
  expect(status.models.find((model) => model.name === "tiny")).toEqual({
    name: "tiny",
    bytes: 77_691_713,
    speed: 5,
    accuracy: 1,
    known: true,
    state: "installed",
    received: 0,
    problem: null,
    languages: [],
    detects: true,
    translates: true,
    license: "MIT",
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

  await expect(invoke(page, "dictation_audio")).rejects.toThrow("There is no recording to attach.");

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
        text: string;
        constructor(text: string) {
          this.text = text;
        }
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
  await expect(bar.locator("span.truncate")).toHaveText("The");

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

test("VOX-09: seek in the spoken reply, stop following on user scroll, return to the word and leave the session", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [
    { ...session(home, []), id: "other", title: "Other" },
    { ...session(home, []), updated: 2 },
  ]);
  seedSession(home, "other", records([{ type: "user", text: "Other question", attachments: [] }]));
  const lines = Array.from({ length: 100 }, (_, i) => "Paragraph " + i + " contains several words.");
  const text = [...lines, "[Switch sessions](ade://session/other)"].join("\n\n");
  seedSession(
    home,
    "voice",
    records([
      { type: "user", text: "Read this", attachments: [] },
      { type: "agent_text", text },
    ]),
  );
  const { page, quit } = await launch(home);
  try {
    await installFakeVoice(page);
    const chat = page.getByTestId("chat");
    const reply = chat.locator('[data-row="text"]');
    const bar = page.getByRole("toolbar", { name: "Read aloud" });
    const back = bar.getByRole("button", { name: "Return to word" });
    const first = reply.getByText(lines[0], { exact: true });
    const last = reply.getByText(lines.at(-1)!, { exact: true });
    const current = () => page.evaluate(() => Array.from(CSS.highlights.get("read-aloud") ?? [], (r) => r.toString()));
    await last.scrollIntoViewIfNeeded();
    await last.hover();
    await reply.getByRole("button", { name: "Read aloud" }).click();
    await expect(first).toBeInViewport();
    await reachWord(page, 10, 1);
    await expect.poll(current).toEqual(["0"]);
    const point = await first.evaluate((p) => {
      const r = document.createRange(),
        t = p.firstChild!;
      r.setStart(t, 12);
      r.setEnd(t, 20);
      const rect = r.getBoundingClientRect();
      return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
    });
    await page.mouse.click(point.x, point.y);
    await expect.poll(async () => (await voiceOf(page)).spoken.at(-1)?.text).toMatch(/^contains several words/);
    await page.mouse.wheel(0, 1200);
    await expect(back).toBeVisible();
    await expect(first).not.toBeInViewport();
    await reachWord(page, 9, 7);
    await expect.poll(current).toEqual(["several"]);
    await expect(first).not.toBeInViewport();
    await back.click();
    await expect(first).toBeInViewport();
    await expect(back).toHaveCount(0);
    const { cancels } = await voiceOf(page);
    await reply.getByRole("link", { name: "Switch sessions" }).click();
    await expect(chat).toHaveAttribute("data-thread", "other");
    await expect(bar).toHaveCount(0);
    await expect.poll(current).toEqual([]);
    await expect.poll(async () => (await voiceOf(page)).cancels).toBeGreaterThan(cancels);
  } finally {
    await quit();
  }
});

test("VOX-09: Read from here omits fenced code and starts with the selected word", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, [])]);
  seedSession(
    home,
    "voice",
    records([
      { type: "user", text: "Read a selection", attachments: [] },
      { type: "agent_text", text: REPLY },
    ]),
  );
  const { page, quit } = await launch(home);
  try {
    await installFakeVoice(page);
    const reply = page.getByTestId("chat").locator('[data-row="text"]');
    await reply.getByText("The build passes now.").evaluate((p) => {
      const range = document.createRange();
      range.setStart(p.firstChild!, 4);
      range.setEnd(p.firstChild!, 9);
      getSelection()!.removeAllRanges();
      getSelection()!.addRange(range);
    });
    await page.getByRole("button", { name: "Read from here" }).click();
    await expect
      .poll(async () => (await voiceOf(page)).spoken.at(-1)?.text)
      .toMatch(/^build passes now\.\s+Run it again tomorrow\.$/);
  } finally {
    await quit();
  }
});

for (const profile of ["acp", "text-only", "apiKey", "chatgpt"]) {
  test("VOX-02: opt-in recording for " + profile + " respects both model and provider", async ({ launch }) => {
    const home = newHome(),
      log = join(home, "voice-command.jsonl"),
      codex = profile === "apiKey" || profile === "chatgpt";
    const program = join(home, codex ? "codex.cjs" : "voice.cjs");
    writeFileSync(log, "");
    writeFileSync(
      program,
      String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const account=process.argv[3],model="sound",threadId="sound",sessionId="sound";
let turn=0;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(method==="initialize")return send({id,result:{userAgent:"ade/0.174.0",agentInfo:{name:"Agent",version:"1"},protocolVersion:1,agentCapabilities:{promptCapabilities:{audio:true}}}});
 if(method==="thread/start")return send({id,result:{thread:{id:threadId},model}});
 if(method==="model/list")return send({id,result:{data:[{model,displayName:"Sound",inputModalities:["text","audio"]}],nextCursor:null}});
 if(method==="account/read")return send({id,result:{account:{type:account}}});
 if(method==="session/new")return send({id,result:{sessionId,configOptions:[{id:"model",category:"model",type:"select",name:"Model",currentValue:model,options:[{name:"Sound",value:model,_meta:{supportsAudioInput:account==="acp"}}]}]}});
 if(method==="session/prompt"||method==="turn/start"){
   require("node:fs").appendFileSync(process.argv[2],JSON.stringify(params.prompt??params.input)+"\n");
   const item={id:"t"+(++turn),status:"inProgress"};
   if(method==="session/prompt"){
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Reply "+turn}}}});
    return send({id,result:{stopReason:"end_turn"}});
   }
   send({id,result:{turn:item}});
   send({method:"item/agentMessage/delta",params:{threadId,turnId:item.id,delta:"Reply "+turn}});
   return send({method:"turn/completed",params:{threadId,turn:{id:item.id,status:"completed"}}});
 }
 if(id!==undefined)send({id,result:{}});
});`,
    );
    seedIndex(home, [session(home, [process.execPath, program, log, profile, ...(codex ? ["app-server"] : [])])]);
    const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
    try {
      const draft = page.getByRole("textbox", { name: "Message", exact: true });
      await draft.fill("hello");
      await draft.press("Enter");
      await expect(page.getByText("Reply 1", { exact: true })).toBeVisible();
      const settings = await openVoicePage(page);
      const raw = settings.getByRole("switch", { name: "Raw audio", exact: true });
      await expect(raw).not.toBeChecked();
      await raw.click();
      await expect.poll(() => savedPrefs(page)).toMatchObject({ rawAudio: true });
      await settings.getByRole("button", { name: "Done", exact: true }).click();
      await expect(settings).toHaveCount(0);
      const accepts = profile === "acp" || profile === "apiKey";
      await draft.fill("Listen");
      await page.getByRole("button", { name: "Start voice input", exact: true }).click();
      await expect(
        page.getByRole("group", { name: accepts ? "Audio recording" : "Voice input", exact: true }),
      ).toBeVisible();
      await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
      if (!accepts) {
        await expect(draft).toHaveValue("Listen " + WORDS);
        await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(0);
        return;
      }
      await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(1);
      await expect(draft).toHaveValue("Listen");
      await expect(page.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
      await draft.press("Enter");
      await expect(page.getByText("Reply 2", { exact: true })).toBeVisible();
      const blocks = JSON.parse(readFileSync(log, "utf8").trim().split("\n").at(-1)!) as {
        type: string;
        data: string;
        path: string;
      }[];
      const audio = blocks.find((b) => b.type === (codex ? "localAudio" : "audio"))!;
      expect(audio).toBeDefined();
      const bytes = codex ? readFileSync(audio.path) : Buffer.from(audio.data, "base64");
      expect(bytes.subarray(0, 12).toString("latin1")).toMatch(/^RIFF.{4}WAVE$/s);
    } finally {
      await quit();
    }
  });
}

test("VOX-04: Whisper runtime controls persist, unload and switch off dictation", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  try {
    const settings = await openVoicePage(page);
    const choose = async (name: string, value: string) => {
      await settings.getByRole("combobox", { name, exact: true }).click();
      await page.getByRole("option", { name: value, exact: true }).click();
    };
    await choose("Speech acceleration", "CPU");
    await choose("Unload model", "Immediately");
    await settings.getByRole("switch", { name: "Streaming transcription" }).click();
    await settings.getByRole("button", { name: "Unload now" }).click();
    await invoke(page, "voice_model_unload");
    await choose("Transcribe with", "Off");
    await expect
      .poll(() => savedPrefs(page))
      .toMatchObject({
        speechAcceleration: "cpu",
        speechModelUnloadTimeout: "immediately",
        speechStreaming: false,
        voiceEngine: "off",
      });
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await expect(page.getByRole("button", { name: "Start voice input", exact: true })).toHaveCount(0);
    await openVoicePage(page);
    await expect(settings.getByRole("combobox", { name: "Speech acceleration" })).toContainText("CPU");
    await expect(settings.getByRole("combobox", { name: "Unload model" })).toContainText("Immediately");
    await expect(settings.getByRole("switch", { name: "Streaming transcription" })).not.toBeChecked();
    await choose("Speech acceleration", "GPU");
    await choose("Transcribe with", "Test voice");
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await expect(page.getByRole("button", { name: "Start voice input", exact: true })).toBeVisible();
  } finally {
    await quit();
  }
});

// The native chooser cannot be driven: the app is told what was picked.
for (const file of ["parakeet.onnx", "ParakeetEncoder.mlmodelc", "canary.safetensors"])
  test(`VOX-03: ${file} cannot be imported, with the formats that can`, async ({ launch }) => {
    const home = newHome();
    seedIndex(home, [session(home)]);
    seedSettings(home, { voice_model: "tiny" });
    const source = join(home, file);
    // A compiled Core ML model is a folder.
    if (file.endsWith(".mlmodelc")) mkdirSync(source);
    else writeFileSync(source, "test");
    const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS, ADE_FAKE_PICKED_VOICE_MODEL: source });
    try {
      const settings = await openVoicePage(page);
      await settings.getByRole("button", { name: "Use existing" }).click();
      await expect(settings.locator("[data-voice-settings] > [role=alert]")).toHaveText(
        "Use a model of the list: a Whisper GGML .bin file, or a Parakeet, Canary or Moonshine .gguf file. Core ML, ONNX and MLX models cannot be imported here.",
      );
      await expect(settings.locator("p", { hasText: "Model in use:" })).toHaveText("Model in use: tiny");
      expect(settingsOf(home)).toEqual({ voice_model: "tiny" });
      expect(existsSync(join(agents(home), "models"))).toBe(false);
    } finally {
      await quit();
    }
  });

test("VOX-03: the four families are filtered by language, and one the CLI cannot run is the app's choice alone", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  seedSettings(home, { voice_model: "tiny", voice_language: "sv" });
  seedModels(home, {
    "ggml-tiny.bin": "made-up",
    "ggml-small.en.bin": "made-up",
    "moonshine-tiny-Q8_0.gguf": "made-up",
    "canary-180m-flash-Q8_0.gguf": "made-up",
  });
  const env = { ADE_FAKE_DICTATION: WORDS };
  const { page, quit } = await launch(home, env);
  try {
    const settings = await openVoicePage(page);
    const local = settings.getByRole("region", { name: "Local models", exact: true });
    const row = (name: string) => local.getByRole("listitem", { name, exact: true });
    const inUse = local.locator("p", { hasText: "Model in use:" });
    const filter = async (name: string) => {
      await local.getByRole("combobox", { name: "Filter by language" }).click();
      await page.getByRole("option", { name, exact: true }).click();
    };
    const shown = async (...names: string[]) => {
      const seen: string[] = [];
      for (const name of names) if ((await row(name).count()) > 0) seen.push(name);
      return seen;
    };
    const one = ["tiny", "small.en", "parakeet-tdt-0.6b-v3", "canary-180m-flash", "canary-1b-v2", "moonshine-tiny"];
    await expect(row("parakeet-tdt-0.6b-v3")).toContainText("25 languages");
    await expect(row("parakeet-tdt-0.6b-v3")).toContainText("CC BY 4.0");
    await expect(row("moonshine-tiny")).toContainText("English only");
    expect(await shown(...one)).toEqual(one);
    // Swedish is no language of the CLI's list: the models bring it.
    await filter("Swedish");
    await expect(row("moonshine-tiny")).toHaveCount(0);
    expect(await shown(...one)).toEqual(["tiny", "parakeet-tdt-0.6b-v3", "canary-1b-v2"]);
    await filter("French");
    await expect(row("canary-180m-flash")).toHaveCount(1);
    expect(await shown(...one)).toEqual(["tiny", "parakeet-tdt-0.6b-v3", "canary-180m-flash", "canary-1b-v2"]);
    await filter("All languages");

    await row("moonshine-tiny").getByRole("button", { name: "Use moonshine-tiny", exact: true }).click();
    await expect(inUse).toHaveText("Model in use: moonshine-tiny");
    await expect(
      local.getByText("moonshine-tiny hears English only, so Voice language sv does not apply."),
    ).toBeVisible();
    await expect(local.getByRole("switch", { name: "Translate to English" })).toBeDisabled();
    // /voice in the CLI, which would look for ggml-moonshine-tiny.bin, keeps its model, and that model its file.
    expect(settingsOf(home)).toEqual({ voice_model: "tiny", voice_language: "sv" });
    await expect(row("tiny").locator("[data-model-state]")).toHaveText("Installed, used by /voice in Agent CLI");
    expect(await buttonsOf(row("tiny"))).toEqual(["Use tiny"]);
    await expect(invoke(page, "voice_model_delete", { name: "tiny" })).rejects.toThrow(
      "/voice in the Agent CLI uses tiny",
    );

    // Canary cannot tell a language, takes only its own four, and translates.
    await row("canary-180m-flash").press("Enter");
    await expect(inUse).toHaveText("Model in use: canary-180m-flash");
    await expect(
      local.getByText("canary-180m-flash does not hear Voice language sv, so it listens for English."),
    ).toBeVisible();
    await expect(local.getByRole("switch", { name: "Translate to English" })).toBeEnabled();
    const language = local.getByRole("combobox", { name: "Language", exact: true });
    await language.click();
    await expect(page.getByRole("option", { name: "Polish", exact: true })).toBeDisabled();
    await page.getByRole("option", { name: "German", exact: true }).click();
    await expect(local.getByText("canary-180m-flash does not hear")).toHaveCount(0);
  } finally {
    await quit();
  }
  const again = await launch(home, env);
  try {
    // Kept over a restart; a Whisper model is one for both again.
    const settings = await openVoicePage(again.page);
    const inUse = settings.locator("p", { hasText: "Model in use:" });
    await expect(inUse).toHaveText("Model in use: canary-180m-flash");
    await settings.getByRole("button", { name: "Use small.en", exact: true }).click();
    await expect(inUse).toHaveText("Model in use: small.en");
    expect(settingsOf(home)).toEqual({ voice_model: "small.en", voice_language: "de" });
  } finally {
    await again.quit();
  }
});

const ggml = process.env.ADE_E2E_GGML_TINY;
const REAL = [
  {
    file: ggml,
    name: "tiny-q5_1",
    filename: "ggml-tiny-q5_1.bin",
    cache: "models--ggerganov--whisper.cpp",
    sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
  },
  {
    file: process.env.ADE_E2E_MOONSHINE_TINY,
    name: "moonshine-tiny",
    filename: "moonshine-tiny-Q8_0.gguf",
    cache: "models--handy-computer--moonshine-tiny-gguf",
    sha256: "2fd348d7b38f97d309cc3ec6848f3f57f537b80244950f07d2637e463f95a3a1",
  },
];
for (const { file, name, filename, cache, sha256 } of REAL)
  for (const source of file ? ["picker", "Handy", "HF"] : []) {
    test(`VOX-03: verify real ${name} before installing from ${source}`, async ({ launch }) => {
      const home = newHome();
      seedIndex(home, [session(home)]);
      seedSettings(home, { voice_model: "tiny" });
      if (source !== "picker") {
        const dir = join(
          home,
          source === "Handy"
            ? ".local/share/com.pais.handy/models"
            : `.cache/huggingface/hub/${cache}/snapshots/revision`,
        );
        mkdirSync(dir, { recursive: true });
        copyFileSync(file!, join(dir, filename));
      }
      const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS, ADE_FAKE_PICKED_VOICE_MODEL: file! });
      try {
        const settings = await openVoicePage(page);
        if (source === "picker") {
          await settings.getByRole("button", { name: "Use existing" }).click();
        } else {
          // Under the fake the app has no curl, so only the cache can give it the model.
          await settings.getByRole("button", { name: `Download ${name}`, exact: true }).click();
        }
        await expect(settings.locator("p", { hasText: "Model in use:" })).toHaveText(`Model in use: ${name}`);
        expect(settingsOf(home).voice_model).toBe(filename.endsWith(".bin") ? name : "tiny");
        expect(
          createHash("sha256")
            .update(readFileSync(modelFile(home, filename)))
            .digest("hex"),
        ).toBe(sha256);
      } finally {
        await quit();
      }
    });
  }

test("VOX-08: prioritized microphones, local ten-second playback and separate transcription", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  try {
    const settings = await openVoicePage(page);
    const mic = settings.getByRole("region", { name: "Microphone tests" });
    const button = (name: string) => mic.getByRole("button", { name, exact: true });
    await button("Locate microphones").click();
    await button("Add microphone Studio microphone").click();
    await button("Add microphone USB microphone").click();
    await button("Move USB microphone up").click();
    await expect
      .poll(() => savedPrefs(page))
      .toMatchObject({ voiceMicrophones: ["USB microphone", "Studio microphone"] });
    await button("Remove microphone Studio microphone").click();
    await expect.poll(() => savedPrefs(page)).toMatchObject({ voiceMicrophones: ["USB microphone"] });
    await button("Test microphone").click();
    await expect(button("Stop test")).toBeEnabled();
    const start = Date.now();
    const local = mic.getByRole("group", { name: "Test recording", exact: true });
    await expect(local).toBeVisible({ timeout: 16000 });
    expect(Date.now() - start).toBeGreaterThan(9000);
    // It can be played: its length is known.
    await expect(local).toContainText(/0:(09|1\d)/);
    await expect(mic.getByText(WORDS)).toHaveCount(0);
    await button("Test transcription").click();
    await button("Stop test").click();
    await expect(mic.getByText(WORDS)).toBeVisible();
    await expect(local).toHaveCount(0);
    await button("Test microphone").click();
    await expect(button("Stop test")).toBeEnabled();
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await openVoicePage(page);
    await expect(button("Move USB microphone down")).toBeDisabled();
    await expect(button("Test microphone")).toBeEnabled();
    await expect(local).toHaveCount(0);
  } finally {
    await quit();
  }
});

test("VOX-07: local cleanup, correction cue, skip and failure without contacting an actual model", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fake curl is a sh script");
  const home = newHome(),
    tools = fakeTools();
  tools.tool(
    "curl",
    `here="$(dirname "$0")"
for last; do :; done
case "$last" in
  http://127.0.0.1:11434/api/tags)
  echo '{"models":[{"name":"voice:latest","size":300000000,"details":{"format":"gguf"}},{"name":"voice:cloud","size":300000000,"details":{"format":"gguf"}}]}' ;;
  http://127.0.0.1:11434/api/generate)
  cat > "$here/body"
  if test -f "$here/slow"; then sleep 2; fi
  if test -f "$here/fail"; then exit 1;fi
  echo '{"response":"Set it to 24."}' ;;
  *) exit 2 ;;
esac`,
  );
  seedIndex(home, [session(home)]);
  seedSettings(home, { voice_language: "en" });
  const { page, quit } = await launch(home, {
    ADE_FAKE_DICTATION: "Uh, set it to 42 hmm 24",
    ADE_MEDIA_TOOLS: tools.dir,
  });
  try {
    const settings = await openVoicePage(page);
    const mic = settings.getByRole("region", { name: "Microphone tests" });
    const cleanup = settings.getByRole("region", { name: "Transcript cleanup" });
    const record = async () => {
      await mic.getByRole("button", { name: "Test transcription" }).click();
      await mic.getByRole("button", { name: "Stop test" }).click();
    };
    await record();
    await expect(mic.getByText("set it to 42 24", { exact: true })).toBeVisible();
    expect(existsSync(join(tools.dir, "body"))).toBe(false);
    await cleanup.getByRole("button", { name: "Find local Ollama models" }).click();
    await cleanup.getByRole("combobox", { name: "Cleanup model" }).click();
    await expect(page.getByRole("option", { name: "voice:cloud" })).toHaveCount(0);
    await page.getByRole("option", { name: "voice:latest" }).click();
    await cleanup.getByLabel("Cleanup instructions").fill("Fix grammar");
    await cleanup.getByLabel("Correction word").fill("hmm");
    await record();
    await expect(mic.getByText("Set it to 24.", { exact: true })).toBeVisible();
    const body = JSON.parse(readFileSync(join(tools.dir, "body"), "utf8"));
    expect(body).toMatchObject({ model: "voice:latest", prompt: "set it to 42 hmm 24", stream: false });
    expect(body.system).toContain("Fix grammar");
    expect(body.system).toContain("hmm");
    tools.file("slow", "");
    await record();
    await mic.getByRole("button", { name: "Skip" }).click();
    await expect(mic.getByText("set it to 42 hmm 24", { exact: true })).toBeVisible();
    tools.file("fail", "");
    await cleanup.getByRole("switch", { name: "Remove filler words" }).click();
    await record();
    await expect(mic.getByText("Uh, set it to 42 hmm 24", { exact: true })).toBeVisible();
  } finally {
    await quit();
  }
});

const silero = process.env.ADE_E2E_SILERO;
if (silero)
  test("VOX-07: verify the Silero model and persist the filter selection", async ({ launch }) => {
    test.skip(process.platform === "win32", "the fake curl is a sh script");
    const home = newHome(),
      tools = fakeTools();
    tools.file("vad.bin", readFileSync(silero));
    tools.tool(
      "curl",
      `here="$(dirname "$0")"
while test "$#" -gt 0;do
 if test "$1" = "--output";then cp "$here/vad.bin" "$2";exit;fi
 shift
done
exit 1`,
    );
    seedIndex(home, [session(home)]);
    const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS, ADE_MEDIA_TOOLS: tools.dir });
    try {
      const settings = await openVoicePage(page);
      const silence = settings.getByRole("switch", { name: "Filter silence" });
      await expect(silence).toBeDisabled();
      await settings.getByRole("button", { name: "Install Silero VAD (885 KB)" }).click();
      await expect(silence).toBeChecked();
      expect(readFileSync(modelFile(home, "ggml-silero-v5.1.2.bin"))).toEqual(readFileSync(silero));
      await silence.click();
      await expect.poll(() => savedPrefs(page)).toMatchObject({ speechSilenceFiltering: false });
    } finally {
      await quit();
    }
  });

// Opt-in Studio fixture. Supply a 16 kHz, mono, signed PCM WAV that says the
// sentence below. Replace microphone capture only. No real device is opened.
const syntheticSpeech = process.env.ADE_E2E_SPEECH_WAV;
if (syntheticSpeech && ggml && silero && process.platform === "darwin")
  test("VOX-07: local Whisper and Silero transcribe synthetic speech on CPU", async ({ launch }) => {
    const home = newHome(),
      tools = fakeTools();
    tools.file("sample.wav", readFileSync(syntheticSpeech));
    tools.tool(
      "ffmpeg",
      `for last; do :; done
cat "$(dirname "$0")/sample.wav" > "$last"
touch "$(dirname "$0")/captured"
dd bs=1 count=1 >/dev/null 2>&1`,
    );
    seedIndex(home, [session(home)]);
    seedSettings(home, { voice_model: "tiny-q5_1", voice_language: "en" });
    const models = join(agents(home), "models");
    mkdirSync(models, { recursive: true });
    copyFileSync(ggml, join(models, "ggml-tiny-q5_1.bin"));
    copyFileSync(silero, join(models, "ggml-silero-v5.1.2.bin"));
    const { page, quit } = await launch(home, { PATH: tools.dir + ":/opt/homebrew/bin:/usr/bin:/bin" });
    try {
      const settings = await openVoicePage(page);
      const choose = async (name: string, option: RegExp) => {
        await settings.getByRole("combobox", { name, exact: true }).click();
        await page.getByRole("option", { name: option }).click();
      };
      await choose("Transcribe with", /^On-device \(Apple\)/);
      await expect(settings.getByRole("switch", { name: "Filter silence" })).toBeDisabled();
      await expect(settings.getByRole("switch", { name: "Remove filler words" })).toBeDisabled();
      await choose("Transcribe with", /^Whisper \(local model\)$/);
      await expect(settings.getByRole("switch", { name: "Filter silence" })).toBeChecked();
      await choose("Speech acceleration", /^CPU$/);
      const mic = settings.getByRole("region", { name: "Microphone tests" });
      await mic.getByRole("button", { name: "Test transcription" }).click();
      await expect.poll(() => existsSync(join(tools.dir, "captured"))).toBe(true);
      await mic.getByRole("button", { name: "Stop test" }).click();
      await expect(mic.getByText(/This is a test of the local speech recognition system/i)).toBeVisible({
        timeout: 30000,
      });
      await settings.getByRole("button", { name: "Unload now" }).click();
    } finally {
      await quit();
    }
  });

// Opt-in, over the network: the smallest model of each family, fetched by the app itself from Hugging Face into the
// test's own home, hears the same synthetic speech. There is no whisper-server on PATH: the app runs them itself.
if (syntheticSpeech && process.env.ADE_E2E_DOWNLOAD_MODELS)
  test("VOX-03: Moonshine, Canary and Parakeet are fetched and transcribe synthetic speech", async ({ launch }) => {
    test.setTimeout(600_000);
    const home = newHome(),
      tools = fakeTools();
    tools.file("sample.wav", readFileSync(syntheticSpeech));
    tools.tool(
      "ffmpeg",
      `for last; do :; done
cat "$(dirname "$0")/sample.wav" > "$last"
touch "$(dirname "$0")/captured"
dd bs=1 count=1 >/dev/null 2>&1`,
    );
    seedIndex(home, [session(home)]);
    seedSettings(home, { voice_model: "tiny", voice_language: "en" });
    const { page, quit } = await launch(home, { PATH: `${tools.dir}:/usr/bin:/bin` });
    try {
      const settings = await openVoicePage(page);
      const local = settings.getByRole("region", { name: "Local models", exact: true });
      const mic = settings.getByRole("region", { name: "Microphone tests" });
      const heard = mic.getByText(/This is a test of the local speech recognition system/i);
      const inUse = local.locator("p", { hasText: "Model in use:" });
      const engine = settings.getByRole("combobox", { name: "Transcribe with", exact: true });
      for (const [family, name] of [
        ["Moonshine", "moonshine-tiny"],
        ["Canary", "canary-180m-flash"],
        ["Parakeet", "parakeet-tdt_ctc-110m"],
      ] as const) {
        await local.getByRole("button", { name: `Download ${name}`, exact: true }).click();
        await expect(inUse).toHaveText(`Model in use: ${name}`, { timeout: 180_000 });
        await engine.click();
        await page.getByRole("option", { name: `${family} (local model)`, exact: true }).click();
        rmSync(join(tools.dir, "captured"), { force: true });
        await mic.getByRole("button", { name: "Test transcription" }).click();
        await expect.poll(() => existsSync(join(tools.dir, "captured"))).toBe(true);
        await mic.getByRole("button", { name: "Stop test" }).click();
        await expect(heard).toBeVisible({ timeout: 60_000 });
      }
      expect(settingsOf(home)).toEqual({ voice_model: "tiny", voice_language: "en" });
      // Unloading ends the process that holds the model, and the next recording starts another.
      await local.getByRole("button", { name: "Unload now" }).click();
      await mic.getByRole("button", { name: "Test transcription" }).click();
      await expect(heard).toHaveCount(0);
      await mic.getByRole("button", { name: "Stop test" }).click();
      await expect(heard).toBeVisible({ timeout: 60_000 });
    } finally {
      await quit();
    }
  });

// Opt-in Studio fixture: the default model, and 16 kHz, mono, signed PCM WAVs of `say -v Zosia` with "Zapisz plik." and
// with a sentence of a few seconds that has "wszystkie testy" in it. Set TMPDIR=/tmp: a socket's path may be about a
// hundred bytes. Replaces microphone capture only.
const [turbo, briefPolish, longPolish] = (process.env.ADE_E2E_LANGUAGE ?? "").split(delimiter);
if (turbo && briefPolish && longPolish && process.platform === "darwin")
  test("SET-14: Whisper tells the language of a sentence, and a chosen one holds for a clip of a second", async ({
    launch,
  }) => {
    test.setTimeout(120_000);
    const home = newHome(),
      tools = fakeTools();
    tools.tool(
      "ffmpeg",
      `for last; do :; done
cat "$(dirname "$0")/sample.wav" > "$last"
touch "$(dirname "$0")/captured"
dd bs=1 count=1 >/dev/null 2>&1`,
    );
    seedIndex(home, [session(home)]);
    const models = join(agents(home), "models");
    mkdirSync(models, { recursive: true });
    copyFileSync(turbo, join(models, "ggml-large-v3-turbo-q5_0.bin"), constants.COPYFILE_FICLONE);
    const { page, quit } = await launch(home, { PATH: tools.dir + ":/opt/homebrew/bin:/usr/bin:/bin" });
    try {
      const settings = await openVoicePage(page);
      const choose = async (name: string, option: string) => {
        await settings.getByRole("combobox", { name, exact: true }).click();
        await page.getByRole("option", { name: option, exact: true }).click();
      };
      await choose("Transcribe with", "Whisper (local model)");
      const mic = settings.getByRole("region", { name: "Microphone tests" });
      const said = async (clip: string) => {
        tools.file("sample.wav", readFileSync(clip));
        rmSync(join(tools.dir, "captured"), { force: true });
        await mic.getByRole("button", { name: "Test transcription" }).click();
        await expect.poll(() => existsSync(join(tools.dir, "captured"))).toBe(true);
        await mic.getByRole("button", { name: "Stop test" }).click();
        await expect(mic.getByRole("button", { name: "Test transcription" })).toBeEnabled({ timeout: 30_000 });
        expect(await mic.getByRole("alert").allInnerTexts()).toEqual([]);
        return mic.getByRole("status").last().innerText({ timeout: 5_000 });
      };
      expect(await invoke(page, "voice_status")).toMatchObject({ language: "auto", model: "large-v3-turbo-q5_0" });
      expect(await said(longPolish)).toContain("wszystkie testy");
      // A second of speech is little to tell a language by: say which one it was heard as, do not ask for the right one.
      test.info().annotations.push({ type: "auto, a second", description: await said(briefPolish) });
      await choose("Language", "Polish");
      await expect.poll(() => settingsOf(home).voice_language).toBe("pl");
      expect(await said(briefPolish)).toMatch(/^zapisz plik/i);
      await choose("Language", "English");
      await expect.poll(() => settingsOf(home).voice_language).toBe("en");
      expect(await said(briefPolish)).not.toMatch(/^zapisz plik/i);
      await settings.getByRole("button", { name: "Unload now" }).click();
    } finally {
      await quit();
    }
  });

test("VOX-10/11: local system voice selection and non-Latin words without native boundaries", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, [])]);
  seedSession(
    home,
    "voice",
    records([
      { type: "user", text: "Read", attachments: [] },
      { type: "agent_text", text: "مرحبا بكم" },
    ]),
  );
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat").locator('[data-row="text"]')).toHaveCount(1);
    await installFakeVoice(page);
    await page.evaluate(() => {
      const synth = window.speechSynthesis;
      Object.assign(synth, {
        getVoices: () => [
          { name: "Online", lang: "en", voiceURI: "online", localService: false },
          { name: "Fixture", lang: "ar", voiceURI: "device-1", localService: true },
        ],
      });
      const speak = synth.speak.bind(synth);
      synth.speak = (utterance) => {
        document.body.dataset.voice = utterance.voice?.voiceURI;
        speak(utterance);
      };
    });
    const settings = await openVoicePage(page);
    const voice = settings.getByRole("combobox", { name: "System voice" });
    await voice.click();
    await expect(page.getByRole("option")).toHaveText(["System default", "Fixture (ar)"]);
    await page.getByRole("option", { name: "Fixture (ar)", exact: true }).click();
    await expect.poll(() => savedPrefs(page)).toMatchObject({ readAloudVoice: "device-1" });
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    const reply = page.getByTestId("chat").locator('[data-row="text"]');
    await reply.hover();
    await reply.getByRole("button", { name: "Read aloud" }).click();
    await expect(page.locator("body")).toHaveAttribute("data-voice", "device-1");
    const caption = page.getByRole("toolbar", { name: "Read aloud" }).locator("span.truncate");
    await expect(caption).toHaveText("بكم");
    await reachWord(page, 0, 5);
    await expect(caption).toHaveText("مرحبا");
    await reply.hover();
    await reply.getByRole("button", { name: "Stop reading", exact: true }).click();
    await page.evaluate(() => {
      window.speechSynthesis.getVoices = () => [];
    });
    await openVoicePage(page);
    await expect(voice).toContainText("Voice unavailable");
    await expect(
      settings.getByText("This voice is no longer available. Choose another voice to read aloud."),
    ).toBeVisible();
    await voice.click();
    await page.getByRole("option", { name: "System default", exact: true }).click();
    await expect.poll(() => savedPrefs(page)).not.toHaveProperty("readAloudVoice");
  } finally {
    await quit();
  }
});
