// Voice input in the composer, from the mic button to words in the draft (plans/ade-t3-evidence/media.md,
// VO-01…VO-15). The app hears the words of ADE_FAKE_DICTATION and never opens a microphone.
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { fakeTools, removeFakeTools } from "./media-fixtures";

test.afterEach(removeFakeTools);

const WORDS = "hello from dictation";
const session = (home: string) => ({
  id: "voice",
  title: "Voice",
  cwd: home,
  updated: 1,
  command: [process.env.ADE_APP!, "--fake-agent"],
});

test("the mic records, shows the words heard so far, and puts them into the draft at the cursor", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  expect(await invoke(page, "dictation_available")).toBe(true);
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const voice = page.locator("[data-voice]");
  const mic = page.getByRole("button", { name: "Start voice input", exact: true });
  await expect(mic).toBeVisible();
  await expect(mic).toHaveAttribute("title", /^Start voice input \((⌘|Ctrl)\+Shift\+D\)$/);
  await expect(mic).toHaveAttribute("aria-pressed", "false");
  // The size of the send button it shares a group with.
  expect(await mic.boundingBox()).toMatchObject({ width: 32, height: 32 });
  await expect(voice).toHaveAttribute("data-voice", "idle");

  await draft.fill("First. Last.");
  await draft.evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(6, 6));
  await mic.click();
  const stop = page.getByRole("button", { name: "Stop voice input", exact: true });
  await expect(stop).toHaveAttribute("aria-pressed", "true");
  await expect(voice).toHaveAttribute("data-voice", "recording");
  // The message field itself turns into the recording, and goes on from the draft before the cursor.
  const pill = page.getByRole("form", { name: "Composer" }).getByRole("group", { name: "Voice input" });
  await expect(pill).toContainText("First. hello from");
  await expect(page.locator('[data-slot="prompt-input-body"]')).toHaveCSS("opacity", "0");
  // The words so far are shown, and the phase is what a screen reader hears.
  await expect(pill.locator("bdi")).toHaveText("hello from");
  await expect(pill.getByRole("status")).toHaveText("Listening…");
  await expect(pill).toContainText(/0:0\d/);
  await expect(pill.getByRole("button", { name: "Discard recording" })).toBeVisible();
  // Nothing reaches the draft before the recording ends.
  await expect(draft).toHaveValue("First. Last.");

  await stop.click();
  await expect(draft).toHaveValue(`First. ${WORDS} Last.`);
  await expect(pill).toHaveCount(0);
  await expect(page.locator('[data-slot="prompt-input-body"]')).toHaveCSS("opacity", "1");
  await expect(voice).toHaveAttribute("data-voice", "idle");
  await expect(mic).toBeVisible();
  await expect(page.getByRole("status").filter({ hasText: "Voice input added to the message." })).toHaveCount(1);
  await quit();
});

test("Escape and the discard button drop a recording and leave the draft as it was", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const voice = page.locator("[data-voice]");
  const mic = page.getByRole("button", { name: "Start voice input", exact: true });
  const pill = page.getByRole("group", { name: "Voice input" });
  await draft.fill("Untouched");

  await mic.click();
  await expect(pill.locator("bdi")).toHaveText("hello from");
  await page.keyboard.press("Escape");
  await expect(pill).toHaveCount(0);
  await expect(voice).toHaveAttribute("data-voice", "idle");
  await expect(draft).toHaveValue("Untouched");

  await mic.click();
  await pill.getByRole("button", { name: "Discard recording" }).click();
  await expect(pill).toHaveCount(0);
  await expect(draft).toHaveValue("Untouched");

  await mic.click();
  await expect(pill.locator("bdi")).toHaveText("hello from");
  await draft.press("Control+c");
  await expect(pill).toHaveCount(0);
  await expect(voice).toHaveAttribute("data-voice", "idle");
  await expect(draft).toHaveValue("Untouched");

  // The next recording is a new one: its words arrive once.
  await draft.fill("");
  await mic.click();
  await expect(pill.locator("bdi")).toHaveText("hello from");
  await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
  await expect(draft).toHaveValue(WORDS);
  await quit();
});

test("the shortcut starts and ends voice input from the draft, and Send while recording sends the words", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  const thread = page.getByTestId("chat");
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const voice = page.locator("[data-voice]");
  await expect(page.getByRole("button", { name: "Start voice input", exact: true })).toBeVisible();

  await draft.fill("Note:");
  await draft.press("ControlOrMeta+Shift+D");
  await expect(voice).toHaveAttribute("data-voice", "recording");
  // The keys stay in the draft while it records.
  await expect(draft).toBeFocused();
  await draft.press("ControlOrMeta+Shift+D");
  await expect(draft).toHaveValue(`Note: ${WORDS}`);
  await expect(voice).toHaveAttribute("data-voice", "idle");

  // Enter while it records ends the recording, adds its words and sends the message.
  await draft.fill("Sent with");
  await draft.press("ControlOrMeta+Shift+D");
  await expect(voice).toHaveAttribute("data-voice", "recording");
  await draft.press("Enter");
  const sent = thread.locator('[data-row="user"]');
  await expect(sent).toHaveCount(1);
  await expect(sent.getByText(`Sent with ${WORDS}`, { exact: true })).toBeVisible();
  await expect(draft).toHaveValue("");
  await expect(voice).toHaveAttribute("data-voice", "idle");
  await quit();
});

test("silence is a note that goes away, and a blocked microphone says how to allow it", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  let app = await launch(home, { ADE_FAKE_DICTATION: "[silence]" });
  let draft = app.page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Untouched");
  await app.page.getByRole("button", { name: "Start voice input", exact: true }).click();
  await expect(app.page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
  await app.page.getByRole("button", { name: "Stop voice input", exact: true }).click();
  const silence = app.page.getByRole("alert").filter({ hasText: "No speech heard" });
  await expect(silence).toBeVisible();
  await expect(silence).toHaveAttribute("title", "Heard nothing.");
  // Nothing to retry and nothing to set up: the note leaves by itself.
  await expect(silence.getByRole("button", { name: /Retry|Try again|Open settings/ })).toHaveCount(0);
  await expect(silence).toHaveCount(0);
  await expect(draft).toHaveValue("Untouched");
  await app.quit();

  const tools = fakeTools();
  app = await launch(home, { ADE_FAKE_DICTATION: "[blocked]", ADE_MEDIA_TOOLS: tools.dir });
  draft = app.page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Still here");
  await expect(
    invoke(app.page, "dictation_start", { channel: "__CHANNEL__:1", options: { mode: "transcribe" } }),
  ).rejects.toThrow("microphone-blocked: Allow Microphone for Agent in System Settings, Privacy & Security.");
  await app.page.getByRole("button", { name: "Start voice input", exact: true }).click();
  const blocked = app.page.getByRole("alert").filter({ hasText: "Mic blocked" });
  await expect(blocked).toBeVisible();
  await expect(blocked).toHaveAttribute("title", "Allow Microphone for Agent in System Settings, Privacy & Security.");
  await expect(app.page.getByRole("group", { name: "Voice input" })).toHaveCount(0);
  const settings = blocked.getByRole("button", { name: "Open settings" });
  if (process.platform === "darwin") {
    await settings.click();
    // The fake writes down what the app would have opened.
    await expect
      .poll(() => tools.opened())
      .toEqual(["x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"]);
  } else {
    // Nothing to open elsewhere: the note itself says what to allow.
    await expect(settings).toHaveCount(0);
    await expect(blocked).toContainText("Allow Microphone for Agent in System Settings, Privacy & Security.");
  }
  await blocked.getByRole("button", { name: "Dismiss" }).click();
  await expect(blocked).toHaveCount(0);
  await expect(app.page.getByRole("button", { name: "Start voice input", exact: true })).toBeEnabled();
  await expect(draft).toHaveValue("Still here");
  await app.quit();
});

test("the mic button is there exactly when an engine of this machine can hear the user", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  // No fake words: the answer is this machine's own. The button is looked at, never pressed, so no microphone opens.
  const { page, quit } = await launch(home);
  const status = (await invoke(page, "voice_status")) as {
    engine: string | null;
    engines: { id: string; live: boolean; available: boolean; reason: string | null }[];
  };
  expect(status.engines.map(({ id, live }) => ({ id, live }))).toEqual([
    ...(process.platform === "darwin" ? [{ id: "apple", live: true }] : []),
    { id: "whisper", live: false },
    // The cloud providers are listed for the user to choose, never picked by the app.
    ...["openai", "xai", "openrouter", "elevenlabs"].map((id) => ({ id, live: false })),
  ]);
  expect(status.engine).toBe(status.engines.find((engine) => engine.available)?.id ?? null);
  const available = await invoke(page, "dictation_available");
  // After a refusal the button stays, and pressing it says what to allow.
  const refused = status.engines.some(({ reason }) => reason?.startsWith("Allow Speech Recognition"));
  expect(available).toBe(status.engine !== null || refused);
  await expect(page.getByRole("textbox", { name: "Message", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Start voice input", exact: true })).toHaveCount(available ? 1 : 0);
  await quit();
});

test("VOX-16 restarting dictation drops the first result and cancelling drops the second", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Keep my draft");
  const start = () =>
    page.evaluate(() => {
      type Message = { message?: { kind: string }; end?: boolean };
      type Bridge = {
        transformCallback: (callback: (raw: Message) => void) => number;
        invoke: (command: string, args: unknown) => Promise<unknown>;
      };
      const w = window as unknown as { __TAURI_INTERNALS__: Bridge; voiceEvents?: string[][] };
      const bridge = w.__TAURI_INTERNALS__;
      const received: string[] = [];
      (w.voiceEvents ??= []).push(received);
      const id = bridge.transformCallback(({ message }) => {
        if (message) received.push(message.kind);
      });
      return bridge.invoke("dictation_start", { channel: `__CHANNEL__:${id}`, options: { mode: "transcribe" } });
    });
  const events = (i: number) =>
    page.evaluate((index) => (window as unknown as { voiceEvents: string[][] }).voiceEvents[index], i);
  await start();
  await expect.poll(() => events(0)).toContain("partial");
  await start();
  await expect.poll(() => events(0)).toContain("stopped");
  await expect.poll(() => events(1)).toContain("partial");
  await invoke(page, "dictation_cancel");
  await expect.poll(() => events(1)).toContain("stopped");
  for (const i of [0, 1])
    expect((await events(i))?.filter((event) => event !== "level")).toEqual(["started", "partial", "stopped"]);
  await expect(draft).toHaveValue("Keep my draft");
  await quit();
});

test("CMD-20: automatic, hold and toggle respect release, repeats and the active draft", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const voice = page.locator("[data-voice]");
  await expect(page.getByRole("button", { name: "Start voice input", exact: true })).toBeVisible();
  for (const mode of ["hold", "auto", "toggle"]) {
    await page.evaluate(
      (voiceShortcutMode) => localStorage.setItem("agent.media.prefs.v1", JSON.stringify({ voiceShortcutMode })),
      mode,
    );
    await draft.fill(mode);
    if (mode === "hold") {
      await draft.press("ControlOrMeta+Shift+D");
    } else {
      await page.keyboard.down("ControlOrMeta");
      await page.keyboard.down("Shift");
      await page.keyboard.down("D");
      await expect(voice).toHaveAttribute("data-voice", "recording");
      await page.keyboard.down("D");
      // Auto switches to push-to-talk after 300 ms.
      await page.waitForTimeout(350);
      await expect(voice).toHaveAttribute("data-voice", "recording");
      await page.keyboard.up("Shift");
      await page.keyboard.up("D");
      await page.keyboard.up("ControlOrMeta");
      if (mode === "toggle") {
        await expect(voice).toHaveAttribute("data-voice", "recording");
        await draft.press("ControlOrMeta+Shift+D");
      }
    }
    await expect(draft).toHaveValue(mode + " " + WORDS);
    await expect(voice).toHaveAttribute("data-voice", "idle");
  }
  await quit();
});
