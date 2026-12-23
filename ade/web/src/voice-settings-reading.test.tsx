// What the Voice page says of reading aloud (VOX-10) for each voice it can use. The answers are made up; no command is
// called.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { ReadingModel, ReadingModels, SpeechChoices } from "./media-ipc";
import { DEFAULT_PREFS, type MediaPrefs } from "./media-prefs";
import { ReadAloudVoice } from "./voice-settings-reading";

const model = (id: string, name: string, change: Partial<ReadingModel> = {}): ReadingModel => ({
  id,
  name,
  bytes: 150_000_000,
  received: 0,
  state: "missing",
  problem: null,
  voices: [
    { id: "one", name: "First voice" },
    { id: "two", name: "Second voice" },
  ],
  languages: ["en"],
  license: "Apache-2.0",
  ...change,
});

const timing = model("word-timing", "Word timing", {
  bytes: 222_071_163,
  voices: [],
  languages: [],
  license: "CC BY-NC 4.0",
});

function read(
  prefs: Partial<MediaPrefs>,
  answers: { key?: "none" | "saved" | "reference"; choices?: SpeechChoices; models?: ReadingModels } = {},
) {
  const client = new QueryClient();
  const { key = "none", choices, models } = answers;
  const company = { xai: "xAI", openrouter: "OpenRouter", elevenlabs: "ElevenLabs" };
  client.setQueryData(["voice-cloud"], {
    providers: Object.entries(company).map(([id, name]) => ({ id, label: name, company: name, key })),
    locked: null,
    onepassword: false,
  });
  if (choices) client.setQueryData(["read-aloud-choices", prefs.readAloudEngine], choices);
  if (models) client.setQueryData(["read-aloud-models"], models);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ReadAloudVoice prefs={{ ...DEFAULT_PREFS, ...prefs }} />
    </QueryClientProvider>,
  )
    .replace(/<([a-z]+)[^>]*role="alert"[^>]*>/g, " ALERT: ")
    .replace(/<[^>]+>/g, " ")
    .replaceAll("&#x27;", "'")
    .replace(/\s+/g, " ");
}

describe("what reads aloud", () => {
  test("the system's voices until another is chosen; off offers nothing to try", () => {
    expect(read({})).toContain("System voice");
    expect(read({})).toContain("Play preview");
    expect(read({ readAloudEngine: "off" })).not.toMatch(/System voice |Play preview/);
  });

  test("a provider in use without a key is an alert here", () => {
    expect(read({ readAloudEngine: "xai" })).toContain("ALERT: There is no xAI API key yet, so it cannot read aloud.");
    expect(read({ readAloudEngine: "xai" })).toContain("goes to xAI, which bills your API key");
    const saved = read(
      { readAloudEngine: "elevenlabs" },
      { key: "saved", choices: { models: [], voices: [{ id: "g", name: "George" }] } },
    );
    expect(saved).not.toContain("ALERT");
    expect(saved).toContain("The ElevenLabs API key is saved in the system keychain.");
  });

  test("a key of the user's own is not opened until they ask, and a voice taken off is named", () => {
    expect(read({ readAloudEngine: "xai" }, { key: "reference" })).toContain("Choose a voice");
    const gone = read(
      { readAloudEngine: "openrouter", readAloudChoices: { openrouter: { model: "a/one", voice: "old" } } },
      { key: "saved", choices: { models: [{ id: "a/one", name: "One", voices: ["new"] }], voices: [] } },
    );
    expect(gone).toContain("ALERT: OpenRouter no longer lists old. Choose another to read aloud.");
  });

  test("local voices: none here, on its way, here, and a computer that runs none", () => {
    const page = (models: ReadingModel[], unavailable: string | null = null) =>
      read({ readAloudEngine: "local" }, { models: { models, word_timing: timing, unavailable } });
    const none = page([model("kokoro-82m", "Kokoro"), model("piper-lessac", "Piper", { license: "MIT" })]);
    expect(none).toContain("ALERT: There is no local voice yet.");
    expect(none).toContain("Its voice was made from recordings licensed for research only.");
    expect(none).toContain("Use existing");
    expect(none).not.toContain("accuracy");
    const coming = page([model("kokoro-82m", "Kokoro", { state: "downloading", received: 75_000_000 })]);
    expect(coming).toContain("Kokoro reads aloud once it is downloaded.");
    expect(coming).toContain("Downloading 50%");
    const here = page([model("kokoro-82m", "Kokoro", { state: "installed" })]);
    expect(here).not.toContain("ALERT");
    expect(here).toContain("In use");
    expect(page([], "Local voices need macOS.")).toContain("ALERT: Local voices need macOS.");
  });

  test("the word timing is there for a voice whose sound the app has, and says what it is and is not", () => {
    const here = [model("kokoro-82m", "Kokoro", { state: "installed" })];
    const page = (word: Partial<ReadingModel>, readAloudEngine: MediaPrefs["readAloudEngine"] = "local") =>
      read(
        { readAloudEngine },
        {
          key: "saved",
          choices: { models: [], voices: [{ id: "eve", name: "Eve" }] },
          models: { models: here, word_timing: { ...timing, ...word }, unavailable: null },
        },
      ).split("Play preview")[1]!;
    const missing = page({});
    expect(missing).toMatch(/Word timing CC BY-NC 4\.0 222 MB Download /);
    expect(missing).toContain("as it always is for words outside the Latin alphabet");
    expect(missing).toContain("non-commercial use only");
    expect(page({ state: "downloading", received: 111_100_000 })).toContain("Downloading 50%");
    const installed = page({ state: "installed" });
    expect(installed).toContain("Installed Delete");
    expect(installed).not.toContain("Use ");
    expect(page({ problem: "The network is down." })).toContain("ALERT: The network is down.");
    expect(page({}, "xai")).toContain("Word timing");
    // The system's voices give no sound to look in, and "Off" reads nothing.
    expect(page({}, "system")).not.toContain("Word timing");
    expect(read({ readAloudEngine: "off" })).not.toContain("Word timing");
  });
});
