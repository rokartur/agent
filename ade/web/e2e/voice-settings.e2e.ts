// The composer's `/voice settings` (plans/ade-t3-evidence/media.md, VS-01 and VS-03 for CMD-20): it opens the Voice
// page of Settings, and nothing of it reaches the model. Only a served session runs commands, so the session is a real
// `agent serve` on a scripted model (serve-fixture.ts). The voice engine is the fake of ADE_FAKE_DICTATION and the one
// model is a few made-up bytes in the test's own home: no microphone opens and nothing is fetched. `/voice` itself is
// voice-command.e2e.ts; the page's own behaviour, with its downloads, is voice.e2e.ts.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke } from "./app";
import { chat, input, openSource, prompts, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

const settingsOf = (home: string): Record<string, unknown> =>
  JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"));

test("/voice settings opens the Voice page, and a choice there lands in the CLI's settings and in no prompt", async ({
  shared,
}) => {
  shared.env.ADE_FAKE_DICTATION = "made-up words";
  const models = join(shared.home, ".agents", "models");
  mkdirSync(models, { recursive: true });
  writeFileSync(join(models, "ggml-tiny.bin"), "a made-up model");
  // What the CLI keeps in its settings: the model provider of this session among it.
  const before = settingsOf(shared.home);
  expect(before).not.toHaveProperty("voice_language");
  expect(before).not.toHaveProperty("voice_model");
  const { page } = await openSource(shared);

  expect(await invoke(page, "voice_status")).toMatchObject({ language: "auto", model: "large-v3-turbo-q5_0" });
  await submit(page, "/voice settings");
  const settings = page.getByRole("region", { name: "Settings" });
  const pages = settings.getByRole("navigation", { name: "Settings pages" });
  await expect(pages.getByRole("button", { name: "Voice", exact: true })).toHaveAttribute("aria-current", "page");
  // Voice is a choice of this device: there is no project scope to pick.
  await expect(settings.getByRole("tablist", { name: "Scope" })).toHaveCount(0);
  for (const section of ["Voice input", "Local models", "Read aloud"])
    await expect(settings.getByRole("region", { name: section, exact: true })).toBeVisible();
  // The command ran in the window: the draft is empty again, no recording started and nothing was sent.
  await expect(input(page)).toHaveValue("");
  await expect(chat(page).locator("[data-voice]")).toHaveAttribute("data-voice", "idle");
  await expect(prompts(page)).toHaveCount(1);
  expect(shared.model.requests).toHaveLength(1);

  // The CLI's two settings are chosen here, and written where the CLI reads them, beside all it keeps there.
  const whisper = settings.getByRole("region", { name: "Local models", exact: true });
  const inUse = whisper.locator("p", { hasText: "Model in use:" });
  await expect(inUse).toHaveText("Model in use: large-v3-turbo-q5_0");
  const tiny = whisper.getByRole("listitem", { name: "tiny", exact: true });
  await expect(tiny.locator("[data-model-state]")).toHaveText("Installed");
  await tiny.getByRole("button", { name: "Use tiny", exact: true }).click();
  await expect(inUse).toHaveText("Model in use: tiny");
  await whisper.getByRole("combobox", { name: "Language", exact: true }).click();
  await page.getByRole("option", { name: "Polish", exact: true }).click();
  await expect(whisper.getByRole("combobox", { name: "Language", exact: true })).toContainText("Polish");
  await expect
    .poll(() => settingsOf(shared.home))
    .toMatchObject({ ...before, voice_model: "tiny", voice_language: "pl" });

  expect(await invoke(page, "voice_status")).toMatchObject({ language: "pl", model: "tiny" });
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(settings).toHaveCount(0);
  await expect(prompts(page)).toHaveCount(1);
  expect(shared.model.requests).toHaveLength(1);
  expect(shared.model.received("/voice settings")).toBe(false);
});
