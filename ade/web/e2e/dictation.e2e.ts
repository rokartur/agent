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
  // T3 Code's composer buttons are 28 px.
  expect(await mic.boundingBox()).toMatchObject({ width: 28, height: 28 });
  await expect(voice).toHaveAttribute("data-voice", "idle");

  await draft.fill("First. Last.");
  await draft.evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(6, 6));
  await mic.click();
  const stop = page.getByRole("button", { name: "Stop voice input", exact: true });
  await expect(stop).toHaveAttribute("aria-pressed", "true");
  await expect(voice).toHaveAttribute("data-voice", "recording");
  const pill = page.getByRole("group", { name: "Voice input" });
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

test("silence is a note that goes away, and a blocked microphone leads to its page of System Settings", async ({
  launch,
}) => {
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
  await app.page.getByRole("button", { name: "Start voice input", exact: true }).click();
  const blocked = app.page.getByRole("alert").filter({ hasText: "Mic blocked" });
  await expect(blocked).toBeVisible();
  await expect(blocked).toHaveAttribute("title", "Allow Microphone for Agent in System Settings, Privacy & Security.");
  await expect(app.page.getByRole("group", { name: "Voice input" })).toHaveCount(0);
  await blocked.getByRole("button", { name: "Open settings" }).click();
  // The fake writes down what the app would have opened.
  await expect
    .poll(() => tools.opened())
    .toEqual(["x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"]);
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
  const status = (await invoke(page, "voice_status")) as { engine: string | null; engines: { id: string }[] };
  expect(status.engines.map((engine) => engine.id)).not.toContain("fake");
  const available = await invoke(page, "dictation_available");
  expect(available).toBe(status.engine !== null);
  await expect(page.getByRole("textbox", { name: "Message", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Start voice input", exact: true })).toHaveCount(available ? 1 : 0);
  await quit();
});
