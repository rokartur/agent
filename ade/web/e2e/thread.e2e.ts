import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import type { Page } from "@playwright/test";

const session = (id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd: process.cwd(),
  updated,
  command: [],
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const pairs = (count: number, reply = (n: number) => `reply ${n}`) =>
  Array.from({ length: count }, (_, n) => [
    { type: "user", text: `prompt ${n}`, attachments: [] },
    { type: "agent_text", text: reply(n) },
  ]).flat();
/** Resolves once two frames have painted: the thread pins its end in the frame after a render. */
const frames = (page: Page) =>
  page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));

const reply = [
  "## Fixed",
  "",
  "The build passes. See ade://session/u for the other half.",
  "",
  "| step | result |",
  "| - | - |",
  "| build | ok |",
  "",
  "[the other session](ade://session/u)",
].join("\n");

test("read aloud can stop a long reply and finishes a short reply", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("speech", 1)]);
  seedSession(home, "speech", records(pairs(2, (n) => (n ? "Done." : "One more sentence. ".repeat(140)))));
  const app = await launch(home);
  try {
    const available = await app.page.evaluate(async () => {
      const speech = window.speechSynthesis;
      if (!speech) return false;
      if (!speech.getVoices().length) {
        await new Promise<void>((resolve) => {
          speech.addEventListener("voiceschanged", () => resolve(), { once: true });
          setTimeout(resolve, 2000);
        });
      }
      if (!speech.getVoices().length) return false;
      const speaks = await new Promise<boolean>((resolve) => {
        const probe = new SpeechSynthesisUtterance("a");
        probe.volume = 0;
        probe.rate = 10;
        const timer = setTimeout(() => {
          speech.cancel();
          resolve(false);
        }, 3000);
        probe.onend = () => {
          clearTimeout(timer);
          resolve(true);
        };
        probe.onerror = () => {
          clearTimeout(timer);
          resolve(false);
        };
        speech.speak(probe);
      });
      if (!speaks) return false;
      const speak = speech.speak.bind(speech);
      speech.speak = (utterance) => {
        utterance.volume = 0;
        speak(utterance);
      };
      return true;
    });
    test.skip(!available, "This host has no system speech voice.");
    const thread = app.page.getByTestId("chat");
    const replies = thread.getByRole("button", { name: "Read aloud" });
    const stop = thread.getByRole("button", { name: "Stop reading" });
    await replies.first().click();
    await expect(stop).toBeVisible();
    await expect.poll(() => app.page.evaluate(() => speechSynthesis.speaking)).toBe(true);
    await stop.click();
    await expect(stop).toHaveCount(0);
    await expect.poll(() => app.page.evaluate(() => speechSynthesis.speaking)).toBe(false);
    await replies.last().click();
    await expect(stop).toBeVisible();
    await expect(stop).toHaveCount(0, { timeout: 10000 });
    await expect(thread.getByRole("alert")).toHaveCount(0);
  } finally {
    await app.quit();
  }
});

test("a missing session folder can return without losing the conversation or draft", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "missing");
  seedIndex(home, [{ ...session("t", 1), cwd, draft: "resume here", command: fakeAgent() }]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByRole("alert")).toContainText(cwd);
  await expect(thread.getByRole("button", { name: "Choose folder" })).toBeVisible();
  await expect(thread.getByText("reply 0")).toBeVisible();
  mkdirSync(cwd);
  await thread.getByRole("button", { name: "Check again" }).click();
  const input = thread.getByRole("textbox", { name: "Message" });
  await expect(input).toHaveValue("resume here");
  await input.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await app.quit();
});

test("the newest HTML render keeps its document while scrolling into the mini player and back", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("player", 1)]);
  seedSession(
    home,
    "player",
    records([
      { type: "agent_html", uri: "ui://old", html: "<p>Older preview</p>" },
      ...pairs(6),
      {
        type: "agent_html",
        uri: "ui://latest",
        html: '<label>Preview note <input value="Original"></label><script>document.querySelector("input").value = "Script ran"</script>',
      },
      ...pairs(35),
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const player = thread.getByRole("toolbar", { name: "HTML preview" });
  await expect(player).toBeInViewport();
  await thread.getByRole("log").focus();
  await app.page.keyboard.press("ControlOrMeta+f");
  const find = thread.getByRole("textbox", { name: "Find in thread" });
  await find.click();
  await find.press("Escape");
  const frame = thread.locator('[data-row="html"] iframe').last();
  await expect(frame).toHaveAttribute("sandbox", "");
  const input = frame.contentFrame().getByRole("textbox", { name: "Preview note" });
  await expect(input).toHaveValue("Original");
  expect(await frame.evaluate((element: HTMLIFrameElement) => element.contentDocument === null)).toBe(true);
  await input.fill("keep this value");
  await player.getByRole("button", { name: "Scroll to the render" }).click();
  await expect(player).toHaveCount(0);
  await expect(frame).toBeInViewport();
  await expect(input).toHaveValue("keep this value");
  const log = thread.getByRole("log");
  await log.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect(player).toBeInViewport();
  await expect(input).toHaveValue("keep this value");
  await player.getByRole("button", { name: "Close the mini player" }).click();
  await expect(player).toHaveCount(0);
  await expect(frame).not.toBeInViewport();
  await app.quit();
});

test("the first prompt opens a centered project composer, then moves the conversation into the thread", async ({
  launch,
}) => {
  const home = newHome();
  const project = join(home, "workshop");
  mkdirSync(project);
  seedIndex(home, [{ ...session("new", 1), cwd: project, command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const heading = thread.getByRole("heading", { name: "What should we build in workshop?" });
  await expect(heading).toBeVisible();
  const form = thread.getByRole("form", { name: "Composer" });
  const bounds = (await thread.boundingBox())!;
  const top = (await heading.boundingBox())!.y;
  const box = (await form.boundingBox())!;
  expect(Math.abs((top + box.y + box.height) / 2 - (bounds.y + bounds.height / 2))).toBeLessThan(12);
  await thread.getByRole("textbox", { name: "Message" }).fill("first prompt");
  await thread.getByRole("textbox", { name: "Message" }).press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(heading).toHaveCount(0);
  await app.quit();
});

test("a scratch thread uses the project-free heading and a waiting thread ends with its PR status", async ({
  launch,
}) => {
  const home = newHome();
  const scratch = join(home, ".agents", "app", "scratch");
  const cwd = join(scratch, "new");
  mkdirSync(cwd, { recursive: true });
  seedIndex(home, [
    { ...session("new", 2), cwd, project: scratch, command: fakeAgent() },
    { ...session("waiting", 1), wake: { label: "api#212", waiting: "checks" } },
  ]);
  seedSession(home, "waiting", records(pairs(2)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByRole("heading", { name: "What should we work on?" })).toBeVisible();
  await app.page.locator('[data-session="waiting"]').click();
  const transcript = thread.getByRole("log");
  const status = transcript.getByRole("status");
  await expect(status).toHaveText("Waiting on api#212 checks");
  expect((await status.boundingBox())!.y).toBeGreaterThan((await transcript.getByText("reply 1").boundingBox())!.y);
  await app.quit();
});

for (const selection of [false, true]) {
  test(`fork from a ${selection ? "selection" : "message"} uses the source worktree HEAD and keeps edits isolated`, async ({
    launch,
  }) => {
    const home = newHome();
    const repo = join(home, "repo");
    const source = join(home, "source");
    mkdirSync(repo);
    const git = (cwd: string, ...args: string[]) =>
      execFileSync("git", ["-c", "user.name=ADE", "-c", "user.email=ade@example.test", ...args], {
        cwd,
        encoding: "utf8",
      }).trim();
    git(repo, "init", "-q");
    writeFileSync(join(repo, "agent.json"), JSON.stringify({ scripts: { setup: "echo ready > setup-ran" } }));
    writeFileSync(join(repo, "tracked"), "base");
    git(repo, "add", ".");
    git(repo, "commit", "-qm", "base");
    git(repo, "worktree", "add", "-qb", "source", source);
    writeFileSync(join(source, "tracked"), "committed on source");
    git(source, "commit", "-qam", "source");
    const head = git(source, "rev-parse", "HEAD");
    writeFileSync(join(source, "tracked"), "source edit");
    seedIndex(home, [
      { ...session("original", 1), cwd: source, project: repo, command: fakeAgent(), draft: "source draft" },
    ]);
    seedSession(home, "original", records(pairs(3)));
    const app = await launch(home);
    const thread = app.page.getByTestId("chat");
    if (selection) {
      await thread.getByText("reply 1", { exact: true }).evaluate((element) => {
        const range = document.createRange();
        range.selectNodeContents(element);
        const selected = window.getSelection()!;
        selected.removeAllRanges();
        selected.addRange(range);
      });
      await thread.getByRole("button", { name: "Fork", exact: true }).click();
    } else {
      await thread.locator('[data-row="user"]').nth(1).getByRole("button", { name: "Fork from here" }).click();
    }
    const dialog = app.page.getByRole("dialog");
    await expect(dialog.getByText("echo ready > setup-ran")).toBeVisible();
    await dialog.getByRole("button", { name: selection ? "Run" : "Skip", exact: true }).click();
    await expect(thread.getByText(/Worktree ready on/)).toBeVisible({ timeout: 30_000 });
    const child = await thread.getAttribute("data-thread");
    expect(child).not.toBe("original");
    const meta = readIndex(home).findLast((record) => record.id === child)!;
    expect(meta.forked_from).toBe("original");
    const cwd = String(meta.cwd);
    expect(git(cwd, "rev-parse", "HEAD")).toBe(head);
    expect(git(cwd, "branch", "--show-current")).not.toBe("source");
    expect(readFileSync(join(cwd, "tracked"), "utf8")).toBe("committed on source");
    writeFileSync(join(cwd, "tracked"), "fork edit");
    expect(readFileSync(join(source, "tracked"), "utf8")).toBe("source edit");
    expect(existsSync(join(cwd, "setup-ran"))).toBe(selection);
    await expect(thread.locator('[data-row="user"]')).toHaveText([/prompt 0/, /prompt 1/]);
    await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue(selection ? "> reply 1\n\n" : "");
    expect(readSession(home, "original")).toHaveLength(6);
    await app.quit();
  });
}

test("Side chat copies history through the selected reply and sends independently in the right dock", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [
    { ...session("source", 1), command: fakeAgent(), agent_session: "source-agent", draft: "main draft" },
  ]);
  seedSession(
    home,
    "source",
    records([{ type: "started", agent_session: "source-agent", resumed: false, version: "1" }, ...pairs(3)]),
  );
  const app = await launch(home);
  const main = app.page.getByTestId("chat");
  await main.getByText("reply 1", { exact: true }).evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const selection = window.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
  });
  await main.getByRole("button", { name: "Side chat" }).click();
  const lane = app.page.locator('[data-testid^="lane-"]');
  await expect(lane.getByRole("textbox", { name: "Message" })).toHaveValue("> reply 1\n\n");
  await expect(lane.locator('[data-row="user"]')).toHaveText([/prompt 0/, /prompt 1/]);
  await expect(lane.getByText("reply 2")).toHaveCount(0);
  await expect(main).toHaveAttribute("data-thread", "source");
  await expect(main.getByRole("textbox", { name: "Message" })).toHaveValue("main draft");
  const side = (await lane.getAttribute("data-thread"))!;
  const meta = readIndex(home).findLast((record) => record.id === side)!;
  expect(meta).toMatchObject({ forked_from: "source", side: true, cwd: process.cwd(), handoff: true });
  expect(meta.parent ?? "").toBe("");
  expect(meta.agent_session).not.toBe("source-agent");
  await expect(app.page.locator(`[data-dock="right"] [data-tab="lane:${side}"]`)).toBeVisible();
  expect(await lane.evaluate((el) => el.getBoundingClientRect().left)).toBeGreaterThan(
    await main.evaluate((el) => el.getBoundingClientRect().left),
  );
  const input = lane.getByRole("textbox", { name: "Message" });
  await input.fill("side question");
  await input.press("Enter");
  await expect(lane.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(main.getByText("side question")).toHaveCount(0);
  await expect(main.getByRole("textbox", { name: "Message" })).toHaveValue("main draft");
  expect(readSession(home, "source")).toHaveLength(7);
  await expect.poll(() => readIndex(home).findLast((record) => record.id === side)?.handoff ?? false).toBe(false);
  await app.quit();
});

test("a remote thread stays readable offline and Retry reconnects the original session", async ({ launch }) => {
  test.skip(process.platform === "win32", "The test relay is a POSIX executable");
  const home = newHome();
  const relay = join(home, "test-relay");
  writeFileSync(
    relay,
    [
      "#!/bin/sh",
      'echo "$@" >> "$HOME/relay-calls"',
      '[ -f "$HOME/online" ] || exit 1',
      "read -r hello || exit 1",
      'echo \'{"server":123,"client":1}\'',
      'echo \'{"session":"original"}\'',
      'echo "$$" > "$HOME/relay-pid"',
      "while read -r message; do :; done",
    ].join("\n"),
    { mode: 0o755 },
  );
  seedIndex(home, [
    {
      ...session("t", 1),
      agent_session: "original",
      draft: "saved note",
      command: [relay, "serve", "--on", "studio-test"],
    },
  ]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 0")).toBeVisible();
  await expect(thread.getByText(/studio-test is unreachable/)).toBeVisible();
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveCount(0);
  await expect(thread.getByRole("button", { name: "Rewind to here" })).toHaveCount(0);
  writeFileSync(join(home, "online"), "");
  await thread.getByRole("button", { name: "Retry connection" }).click();
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue("saved note");
  await expect(thread.getByText(/studio-test is unreachable/)).toHaveCount(0);
  const calls = readFileSync(join(home, "relay-calls"), "utf8").trim().split("\n");
  expect(calls.length).toBeGreaterThanOrEqual(2);
  for (const call of calls) expect(call).toContain("--on studio-test --session original");
  await thread.getByRole("textbox", { name: "Message" }).fill("edited before disconnect");
  unlinkSync(join(home, "online"));
  process.kill(Number(readFileSync(join(home, "relay-pid"), "utf8")), "SIGTERM");
  await expect(thread.getByText(/studio-test is unreachable/)).toBeVisible();
  await expect(thread.getByText("reply 0")).toBeVisible();
  writeFileSync(join(home, "online"), "");
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue("edited before disconnect");
  expect(readFileSync(join(home, "relay-calls"), "utf8")).toContain("--on studio-test --server 123");
  await app.quit();
});

test("an archived thread opens read-only from its link and unarchives with its saved draft", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("active", 1), { ...session("past", 2), archived: true, draft: "saved draft" }]);
  seedSession(home, "active", records([{ type: "agent_text", text: "[Past thread](ade://session/past)" }]));
  seedSession(home, "past", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await thread.getByRole("link", { name: "Past thread" }).click();
  await expect(thread).toHaveAttribute("data-thread", "past");
  await expect(thread.getByText("reply 0")).toBeVisible();
  await expect(thread.getByText("This session is archived.")).toBeVisible();
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveCount(0);
  await expect(thread.getByRole("button", { name: "Rewind to here" })).toHaveCount(0);
  await thread.getByRole("button", { name: "Unarchive" }).click();
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue("saved draft");
  await expect(thread.getByRole("button", { name: "Rewind to here" })).toHaveCount(1);
  await app.quit();
});

test("a stored session's thread shows its rows, a call's detail, and a session link opens that session", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("t", 2), session("u", 1)]);
  seedSession(
    home,
    "t",
    records([
      { type: "user", text: "Fix the build", attachments: [] },
      { type: "turn_start" },
      { type: "thought", text: "The linker fails." },
      {
        type: "tool_call",
        id: "c1",
        title: "cargo build",
        kind: "execute",
        status: "pending",
        input: { command: "cargo build" },
        content: [],
        locations: [],
      },
      {
        type: "tool_update",
        id: "c1",
        status: "completed",
        title: null,
        content: [{ type: "content", content: { type: "text", text: "Finished dev profile" } }],
        output: { exit_code: 0 },
        input: null,
      },
      { type: "agent_text", text: reply },
      { type: "turn_end", stop_reason: "end_turn", tokens: { input: 14_200, output: 300, cached: 0, total: 14_500 } },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread).toHaveAttribute("data-thread", "t");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  await expect.poll(kinds).toEqual(["user", "footer", "thought", "tools", "text"]);
  await expect(thread.locator('[data-row="footer"]')).toContainText("Worked for 5 s");
  await expect(thread.locator('[data-row="footer"]')).toContainText("14k in, 300 out");
  await expect(thread.getByRole("heading", { name: "Fixed" })).toBeVisible();
  await expect(thread.getByRole("table")).toContainText("build");

  await thread.getByRole("button", { name: "1 tool call: cargo build" }).click();
  await thread.getByRole("button", { name: "cargo build", exact: true }).click();
  await expect(thread.locator('[data-row="tools"]')).toContainText("$ cargo build");
  await expect(thread.locator('[data-row="tools"]')).toContainText("Finished dev profile");
  await expect(thread.locator('[data-row="tools"]')).toContainText("exit code 0");

  await thread.getByRole("link", { name: "the other session" }).click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await app.quit();
});

test("a thread of 2,000 rows draws only the rows on screen and opens at its end", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("long", 1)]);
  seedSession(home, "long", records(pairs(1_000)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 999", { exact: true })).toBeInViewport();
  expect(await thread.locator("[data-row]").count()).toBeLessThan(60);
  await app.quit();
});

test("mod+f finds in the thread, steps to each match off screen and paints the one shown", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("long", 1)]);
  seedSession(home, "long", records(pairs(1_000, (n) => (n === 0 || n === 500 ? `the Needle ${n}` : `reply ${n}`))));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.getByText("reply 999", { exact: true })).toBeInViewport();
  await thread.getByRole("log").click();
  await app.page.keyboard.press("ControlOrMeta+f");
  const find = thread.getByRole("textbox", { name: "Find in thread" });
  await expect(find).toBeFocused();
  await find.fill("needle");
  const bar = thread.getByRole("search");
  await expect(bar).toContainText("1 of 2");
  await expect(thread.getByText("the Needle 0")).toBeInViewport();
  const painted = () =>
    app.page.evaluate(() => [CSS.highlights.get("find-current")?.size, CSS.highlights.get("find")?.size]);
  await expect.poll(painted).toEqual([1, 0]);
  await find.press("Enter");
  await expect(bar).toContainText("2 of 2");
  await expect(thread.getByText("the Needle 500")).toBeInViewport();
  await find.press("Shift+Enter");
  await expect(bar).toContainText("1 of 2");
  await find.fill("no such text");
  await expect(bar).toContainText("No matches");
  await find.press("Escape");
  await expect(bar).toHaveCount(0);
  await expect.poll(painted).toEqual([undefined, undefined]);
  await app.quit();
});

test("opening a row at the end keeps its trigger at the same y, and the pill scrolls back to the end", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("long", 1)]);
  const last = { type: "tool_call", id: "c", title: "cargo build", kind: "execute", status: "completed" };
  seedSession(
    home,
    "long",
    records([...pairs(1_000), { ...last, input: { command: "cargo build" }, content: [], locations: [] }]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const trigger = thread.getByRole("button", { name: "1 tool call: cargo build" });
  await expect(trigger).toBeInViewport();
  await frames(app.page);
  // Measure inside the renderer. Playwright's next boundingBox() can run after a later frame
  // has already corrected a one-frame jump.
  await trigger.evaluate((button) => {
    button.addEventListener(
      "click",
      () => {
        const before = button.getBoundingClientRect().y;
        let maxDrift = 0;
        let expandedFrames = 0;
        const sample = () => {
          maxDrift = Math.max(maxDrift, Math.abs(button.getBoundingClientRect().y - before));
          if (button.getAttribute("aria-expanded") === "true" && ++expandedFrames === 2) {
            button.dataset.disclosureDrift = String(maxDrift);
            return;
          }
          requestAnimationFrame(sample);
        };
        requestAnimationFrame(sample);
      },
      { capture: true, once: true },
    );
  });
  await trigger.click();
  await expect(trigger).toHaveAttribute("data-disclosure-drift", "0");
  await expect(thread.getByRole("button", { name: "cargo build", exact: true })).toBeVisible();

  const pill = thread.getByRole("button", { name: "Scroll to bottom" });
  await expect(pill).toHaveCount(0);
  await thread.getByRole("log").hover();
  await app.page.mouse.wheel(0, -3_000);
  await expect(pill).toBeVisible();
  await pill.click();
  await expect(thread.getByRole("button", { name: "cargo build", exact: true })).toBeInViewport();
  await expect(pill).toHaveCount(0);
  await app.quit();
});

test("quoting selected reply lines keeps the unsent draft and focuses the composer", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("quote", 1)]);
  seedSession(
    home,
    "quote",
    records([
      { type: "user", text: "first prompt", attachments: [] },
      { type: "agent_text", text: "first line  \nsecond line" },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("My draft");
  const toolbar = thread.getByRole("toolbar", { name: "Reply selection" });
  await expect(toolbar).toHaveCount(0);
  const paragraph = thread.locator('[data-row="text"] p').first();
  const selectLines = () =>
    paragraph.evaluate((paragraph) => {
      const range = document.createRange();
      range.selectNodeContents(paragraph);
      const selection = window.getSelection()!;
      selection.removeAllRanges();
      selection.addRange(range);
      return selection.toString().trim();
    });
  expect(await selectLines()).toBe("first line\nsecond line");
  await toolbar.getByRole("button", { name: "Quote" }).click();
  await expect(composer).toHaveValue("My draft\n\n> first line\n> second line\n\n");
  await expect(composer).toBeFocused();
  await expect(toolbar).toHaveCount(0);
  await selectLines();
  await toolbar.getByRole("button", { name: "Comment" }).click();
  const note = thread.getByRole("textbox", { name: "Comment on selected text" });
  await expect(note).toBeFocused();
  await expect(thread.getByRole("button", { name: "Add to draft" })).toBeDisabled();
  await note.fill("discard me");
  await note.press("Escape");
  await expect(note).toHaveCount(0);
  await expect(composer).toHaveValue("My draft\n\n> first line\n> second line\n\n");
  await selectLines();
  await toolbar.getByRole("button", { name: "Comment" }).click();
  await note.fill("Please explain the second line");
  await thread.getByRole("button", { name: "Add to draft" }).click();
  await expect(composer).toHaveValue(
    "My draft\n\n> first line\n> second line\n\n> first line\n> second line\n\nPlease explain the second line",
  );
  await expect(composer).toBeFocused();
  await app.quit();
});

test("rewind to here retires that prompt and all after it and drafts it; copy takes the reply", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("t", 1)]);
  seedSession(home, "t", records(pairs(3)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  await expect.poll(kinds).toEqual(["user", "text", "user", "text", "user", "text"]);

  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  const reply = thread.locator('[data-index="1"]');
  await reply.hover();
  await reply.getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("reply 0");

  const prompt = thread.locator('[data-index="2"]');
  await prompt.hover();
  await prompt.getByRole("button", { name: "Edit as a new prompt" }).click();
  const draft = thread.getByRole("textbox", { name: "Message" });
  await expect(draft).toHaveValue("prompt 1");
  await expect(draft).toBeFocused();
  await draft.fill("edited prompt");
  await expect(prompt.getByText("prompt 1", { exact: true })).toBeVisible();
  await expect.poll(kinds).toEqual(["user", "text", "user", "text", "user", "text"]);
  await prompt.getByRole("button", { name: "Rewind to here" }).click();
  await expect.poll(kinds).toEqual(["user", "text", "divider"]);
  await expect(thread.getByRole("separator")).toHaveText("Rewound the conversation");
  const stored = readIndex(home).findLast((record) => record.id === "t")!;
  expect([stored.draft, stored.handoff]).toEqual(["prompt 1", true]);
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue("prompt 1");
  await app.quit();
});

test("the minimap shows a turn on a click and scrolls through the rows on a drag", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("long", 1)]);
  // Ten lines a reply, so 100 ticks lie apart on the rail.
  seedSession(home, "long", records(pairs(100, (n) => Array.from({ length: 10 }, () => `reply ${n}`).join("\n\n"))));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const minimap = thread.getByRole("navigation", { name: "Turns" });
  await expect(minimap.getByRole("button")).toHaveCount(100);
  await minimap.getByRole("button", { name: "prompt 0", exact: true }).click();
  await expect(thread.getByText("prompt 0", { exact: true })).toBeInViewport();

  const rail = (await minimap.boundingBox())!;
  await app.page.mouse.move(rail.x + rail.width / 2 + 3, rail.y + rail.height / 2);
  await app.page.mouse.down();
  await app.page.mouse.move(rail.x + rail.width / 2 + 3, rail.y + rail.height * 0.75, { steps: 4 });
  await app.page.mouse.up();
  // Three quarters down the rail is row 150 of 200, the prompt of turn 75.
  await expect(thread.locator('[data-index="150"]')).toBeInViewport();
  await expect(thread.getByText("prompt 0", { exact: true })).not.toBeInViewport();
  await app.quit();
});

test("a click on the title renames the session; Escape keeps the old name", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("t", 1)]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home);
  // Inside <main>, a <header> has no banner role.
  const header = app.page.locator("header");
  await header.getByRole("button", { name: "T", exact: true }).click();
  const field = header.getByRole("textbox", { name: "Session title" });
  await field.fill("Discarded");
  await field.press("Escape");
  await expect(header.getByRole("button", { name: "T", exact: true })).toBeVisible();

  await header.getByRole("button", { name: "T", exact: true }).click();
  await field.fill("Renamed");
  await field.press("Enter");
  await expect(header.getByRole("button", { name: "Renamed" })).toBeVisible();
  await expect(app.page.locator('[data-session="t"]')).toContainText("Renamed");
  const titles = readIndex(home).flatMap((record) => (record.id === "t" ? [record.title] : []));
  expect(titles.at(-1)).toBe("Renamed");
  expect(titles).not.toContain("Discarded");
  for (const [region, name] of [
    ["right", "Right panel"],
    ["bottom", "Bottom panel"],
  ]) {
    const button = app.page.getByRole("button", { name, exact: true });
    const panel = app.page.locator(`[data-dock="${region}"]`);
    const open = (await button.getAttribute("aria-pressed")) === "true";
    await button.click();
    await expect(button).toHaveAttribute("aria-pressed", String(!open));
    await expect(panel).toBeVisible({ visible: !open });
    await button.click();
    await expect(button).toHaveAttribute("aria-pressed", String(open));
    await expect(panel).toBeVisible({ visible: open });
  }
  await app.quit();
});

test("a thread marks where the events since the last visit start, and leaving it moves the mark", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session("t", 2), seen: 1 }, session("u", 1)]);
  seedSession(home, "t", records(pairs(2)));
  seedSession(home, "u", records(pairs(1)));
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread).toHaveAttribute("data-thread", "t");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  await expect.poll(kinds).toEqual(["user", "text", "divider", "user", "text"]);
  await expect(thread.getByRole("separator")).toHaveText("New since your last visit");

  await app.page.locator('[data-session="u"]').click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.seen).toBe(3);
  await app.page.locator('[data-session="t"]').click();
  await expect.poll(kinds).toEqual(["user", "text", "user", "text"]);
  await app.quit();
});

test("a prompt from the composer resumes the agent, streams its reply into the thread, and stays after a restart", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session("t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records(pairs(1)));
  let app = await launch(home);
  let thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hello");
  await composer.press("Enter");
  await expect(composer).toHaveValue("");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.locator('[data-row="user"]').last()).toHaveText(/hello/);
  // session/resume keeps the id it was given, so the stored one was resumed rather than replaced. The turn ended while
  // shown, so it is not unread.
  await expect
    .poll(() => {
      const stored = readIndex(home).findLast((record) => record.id === "t")!;
      return [stored.agent_session, stored.working, stored.unread ?? false];
    })
    .toEqual(["fake-old", false, false]);
  await app.quit();

  app = await launch(home);
  thread = app.page.getByTestId("chat");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.locator('[data-row="user"]')).toHaveText([/prompt 0/, /hello/]);
  await app.quit();
});

test("a turn's start and end are announced through the chat's live region", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session("t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const region = thread.getByRole("status").first();
  await expect(region).toHaveText("");
  // Every text the region takes, since a fast turn passes "working" before a poll would see it.
  await region.evaluate((element) => {
    const said: string[] = [];
    (window as unknown as { said: string[] }).said = said;
    new MutationObserver(() => said.push(element.textContent ?? "")).observe(element, {
      childList: true,
      characterData: true,
      subtree: true,
    });
  });
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hello");
  await composer.press("Enter");
  await expect
    .poll(() => app.page.evaluate(() => (window as unknown as { said: string[] }).said))
    .toEqual(["Agent working", "Agent done"]);
  await app.quit();
});

test("a prompt sent while the agent works waits in the queue, and Stop ends the turn so it goes next", async ({
  launch,
}) => {
  const home = newHome();
  const ready = join(home, "start-agent");
  // Hold the fake agent before its handshake so Stop always happens during a cold launch.
  const gate = `
    const [ready, exe, ...args] = process.argv.slice(1);
    const timer = setInterval(() => {
      if (!require("node:fs").existsSync(ready)) return;
      clearInterval(timer);
      process.exit(require("node:child_process").spawnSync(exe, args, { stdio: "inherit" }).status ?? 1);
    }, 20);
  `;
  seedIndex(home, [{ ...session("t", 1), cwd: home, command: [process.execPath, "-e", gate, ready, ...fakeAgent()] }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  // The fake agent holds a prompt of "hold" until it is cancelled.
  await composer.fill("hold");
  await composer.press("Enter");
  await expect(thread.getByRole("button", { name: "Stop" })).toBeVisible();
  await expect(app.page.locator('[data-session="t"]')).toContainText("Working");
  await composer.fill("next");
  await composer.press("Enter");
  await expect(thread.getByRole("list", { name: "Queued messages" })).toHaveText(/next/);
  await thread.getByRole("button", { name: "Stop" }).click();
  writeFileSync(ready, "");
  await expect(thread.locator('[data-row="user"]')).toHaveText([/hold/, /next/]);
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(thread.getByRole("button", { name: "Send message" })).toBeVisible();
  await app.quit();
});

test("a new session's agent starts before its first prompt, and its model picker sets the model and keeps it", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session("t", 1), command: fakeAgent() }]);
  const models = { ADE_FAKE_MODELS: "fast-1,deep-2" };
  let app = await launch(home, models);
  let thread = app.page.getByTestId("chat");
  await thread.getByRole("button", { name: "Model: fast-1" }).click();
  await app.page.getByRole("menuitemradio", { name: "deep-2" }).click();
  await expect(thread.getByRole("button", { name: "Model: deep-2" })).toBeVisible();
  await expect(thread.getByRole("separator")).toHaveText("Model: deep-2");
  await app.page.keyboard.press("ControlOrMeta+Shift+M");
  await expect(thread.getByRole("button", { name: "Model: fast-1" })).toBeVisible();
  await app.quit();

  app = await launch(home, models);
  thread = app.page.getByTestId("chat");
  await expect(thread.getByRole("button", { name: "Model: fast-1" })).toBeVisible();
  await app.quit();
});

test("text left in the composer is the session's draft when the thread opens again", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("t", 2), session("u", 1)]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await thread.getByRole("textbox", { name: "Message" }).fill("half a thought");
  await app.page.locator('[data-session="u"]').click();
  await expect(thread).toHaveAttribute("data-thread", "u");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.draft).toBe("half a thought");
  await app.page.locator('[data-session="t"]').click();
  await expect(thread.getByRole("textbox", { name: "Message" })).toHaveValue("half a thought");
  await app.quit();
});

test("a file added to the composer goes with the prompt, kept in the store", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session("t", 1), command: fakeAgent() }]);
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await thread
    .locator('input[type="file"]')
    .setInputFiles({ name: "../notes.md", mimeType: "text/markdown", buffer: Buffer.from("# notes") });
  const attachment = thread.getByRole("form", { name: "Composer" }).locator('[data-slot="attachment"]');
  await expect(attachment).toHaveAttribute("data-state", "done");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("read this");
  await composer.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  const prompt = readSession(home, "t")
    .map((record) => record.event as { type: string; attachments?: string[] })
    .find((event) => event.type === "user")!;
  expect(prompt.attachments).toHaveLength(1);
  const [path] = prompt.attachments!;
  expect(path).toContain(join(home, ".agents", "app", "blobs"));
  expect(readFileSync(path, "utf8")).toBe("# notes");

  // An image in the prompt shows as its thumbnail in the prompt's row.
  await thread.locator('input[type="file"]').setInputFiles({ name: "dot.png", mimeType: "image/png", buffer: PNG });
  await expect(attachment.filter({ has: app.page.getByRole("button", { name: "Remove dot.png" }) })).toHaveAttribute(
    "data-state",
    "done",
  );
  await composer.fill("and this");
  await composer.press("Enter");
  await expect(thread.getByRole("img", { name: "dot.png" })).toHaveAttribute("src", /^data:image\/png;base64,/);
  await app.quit();
});

test("the composer's / and $ menus insert the agent's commands and skills, and @ its folder's files", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(join(repo, "docs"), { recursive: true });
  writeFileSync(join(repo, "docs", "notes.md"), "# notes");
  execFileSync("git", ["init", "-q"], { cwd: repo });
  seedIndex(home, [{ ...session("t", 1), command: fakeAgent(), cwd: repo }]);
  const app = await launch(home, { ADE_FAKE_COMMANDS: "review,skill:ponytail" });
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  // The warm start sends the commands before any prompt.
  await composer.click();
  await composer.pressSequentially("/rev");
  await app.page.getByRole("option", { name: /\/review/ }).click();
  await expect(composer).toHaveValue("/review ");
  await composer.fill("");
  await composer.pressSequentially("$pony");
  await expect(app.page.getByRole("option")).toHaveCount(1);
  await app.page.keyboard.press("Enter");
  await expect(composer).toHaveValue("/skill:ponytail ");
  await composer.fill("");
  await composer.pressSequentially("see @note");
  await app.page.getByRole("option", { name: "docs/notes.md" }).click();
  await expect(composer).toHaveValue("see @docs/notes.md ");
  await app.quit();
});

test("the agent picker moves a prompted session to another agent, whose next prompt carries the history", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fake OpenCode is a sh script");
  const home = newHome();
  // OpenCode on PATH is the fake agent under its name.
  const bin = join(home, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "opencode"), `#!/bin/sh\nexec "${process.env.ADE_APP}" --fake-agent\n`, { mode: 0o755 });
  seedIndex(home, [{ ...session("t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records(pairs(1)));
  const app = await launch(home, { PATH: `${bin}:${process.env.PATH}` });
  const thread = app.page.getByTestId("chat");
  await thread.getByRole("button", { name: /^Agent: / }).click();
  await app.page.getByRole("menuitemradio", { name: "OpenCode" }).click();
  await expect(thread.getByRole("button", { name: "Agent: OpenCode" })).toBeVisible();
  await expect(thread.getByText(/^Handed off from /)).toBeVisible();
  await expect
    .poll(() => readIndex(home).findLast((record) => record.id === "t"))
    .toMatchObject({ command: ["opencode", "acp"], handoff: true });
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("go on");
  await composer.press("Enter");
  await expect(thread.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect.poll(() => readIndex(home).findLast((record) => record.id === "t")?.handoff ?? false).toBe(false);
  await app.quit();
});

/** A 1 by 1 transparent PNG. */
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
  "base64",
);

/** The built app as a fake ACP agent: 3 chunks per prompt, and a prompt of "hold" held until cancelled. */
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];
