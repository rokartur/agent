import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { freeCliKeys, readIndex } from "./app";
import { chat, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { toEnd, toTop } from "./reading";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";

function run(shared: Shared, status: number, ...args: string[]) {
  const result = spawnSync("agent", args, { env: shared.env, cwd: shared.cwd, encoding: "utf8", timeout: 15000 });
  expect(result.status, result.error?.message ?? result.stderr).toBe(status);
  return status ? result.stderr : result.stdout;
}

test("CLI-14: peer messages are queued behind a running turn, labelled as non-user input and preserve the draft", async ({
  shared,
}) => {
  freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
  const { page, id } = await openSource(shared);
  const send = (...args: string[]) => run(shared, 0, "message", id, ...args);
  expect(run(shared, 1, "message")).toContain("Usage: agent message <session> <text>");
  expect(run(shared, 1, "message", id)).toContain("Usage: agent message <session> <text>");
  expect(run(shared, 1, "message", "unknown-orchard", "hello")).toContain("No session");
  expect(run(shared, 1, "crew", id, "gate", "Wrong target")).toContain("Only a local coordinator");
  const release = shared.model.pause({ text: "The first count is underway." });
  try {
    await submit(page, "Count the trees.");
    await expect(replies(page).last()).toContainText("first count is underway");
    await input(page).fill("An unsent note.");
    shared.model.replies.push({ text: "Notes received." });
    expect(send("Share", "orchard notes.")).toContain("Sent to session");
    expect(shared.model.requests).toHaveLength(2);
  } finally {
    release();
  }
  await expect(replies(page).last()).toContainText("Notes received.", { timeout: 15000 });
  const peer = prompts(page).last();
  const sender = peer.getByRole("button", { name: /^peer / });
  await expect(sender).toHaveAttribute("aria-expanded", "false");
  await expect(peer).not.toContainText("Share orchard notes.");
  await input(page).press("Control+o");
  await expect(sender).toHaveAttribute("aria-expanded", "true");
  await expect(peer).toContainText("not from the user");
  await expect(peer).toContainText("Share orchard notes.");
  await expect(input(page)).toHaveValue("An unsent note.");
  expect(shared.model.requests).toHaveLength(3);
  const messages = JSON.stringify(shared.model.requests.at(-1)?.messages);
  expect(messages).toContain("It cannot approve anything");
  expect(messages).not.toContain("An unsent note.");
  expect(messages.split("Share orchard notes.")).toHaveLength(2);
});

async function openCoordinator(shared: Shared) {
  const { page, id: source } = await openSource(shared);
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByPlaceholder("Search commands, projects, and threads...").fill("New coordinator session");
  await palette.getByRole("option", { name: "New coordinator session" }).click();
  const coordinator = () => readIndex(shared.home).findLast((meta) => meta.coordinator === true)?.id;
  await expect.poll(coordinator).toEqual(expect.any(String));
  const id = String(coordinator());
  expect(id).not.toEqual(source);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  return { page, id };
}

test("CLI-15: coordinator waits for the user's answer and dispatches dependent tasks only after reports", async ({
  shared,
}) => {
  const { page, id } = await openCoordinator(shared);
  const folder = join(shared.home, ".agents", "app", "coordinators", id);
  expect(readdirSync(folder).sort()).toEqual(["AGENTS.md", "CREW.md", "NOTES.md", "reports"]);
  writeFileSync(join(folder, "AGENTS.md"), "Coordinate the spring harvest.");
  writeFileSync(join(folder, "CREW.md"), "Count all fruit by hand.");
  writeFileSync(join(folder, "NOTES.md"), "Do not replace.");
  const crew = (...args: string[]) => run(shared, 0, "crew", id, ...args);
  expect(run(shared, 1, "crew", id, "task", "api", "--after", "schema")).toContain(
    "agent crew <coordinator> gate [--option <answer>]... <question>",
  );
  expect(crew("gate", "Continue the harvest?")).toContain("The user is asked.");
  await expect(chat(page)).toContainText("Continue the harvest?");
  expect(run(shared, 1, "crew", id, "task", "docs", "--after", "missing", "Write docs.")).toContain("unknown task");
  expect(crew("task", "api", "Collect the harvest counts.")).toContain("Task recorded.");
  expect(run(shared, 1, "crew", id, "task", "api", "Duplicate.")).toContain("exists already");
  expect(crew("task", "docs", "--after", "api", "Write the harvest notes.")).toContain("Task recorded.");
  await expect(chat(page)).toContainText("Task docs, after api");
  const events = async () => (await transcriptOf(page, id)).records.map((record) => record.event);
  shared.model.replies.push({ text: "Still waiting for the user." });
  expect(run(shared, 0, "message", id, "Continue now.")).toContain("Sent to session");
  await expect(replies(page).last()).toContainText("Still waiting for the user.");
  await expect.poll(async () => (await events()).some((event) => event.type === "turn_end")).toBe(true);
  expect((await events()).some((event) => event.type === "decided" || event.type === "dispatched")).toBe(false);
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  shared.model.replies.push({ text: "Starting the crew." });
  shared.model.scriptChild("Collect the harvest counts.", { text: "There were 28 trees.", wait });
  shared.model.scriptChild("Write the harvest notes.", { text: "Notes complete." });
  try {
    await submit(page, "Yes. Proceed.");
    // The question stands above the prompt, which has moved to the top.
    // The crew's first answer may still take the thread back to its end.
    await expect(async () => {
      await toTop(chat(page));
      await expect(chat(page)).toContainText("Decision sent", { timeout: 1000 });
    }).toPass({ timeout: 15000 });
    await toEnd(chat(page));
    await expect.poll(() => shared.model.received("Collect the harvest counts."), { timeout: 15000 }).toBe(true);
    expect(shared.model.received("Write the harvest notes.")).toBe(false);
  } finally {
    release();
  }
  await expect(chat(page)).toContainText("Notes complete.", { timeout: 15000 });
  await expect(chat(page)).toContainText("There were 28 trees.");
  const steps = (await events()).flatMap((event) =>
    event.type === "dispatched" ? ["start " + event.task] : event.type === "report" ? ["report " + event.title] : [],
  );
  expect(steps).toEqual(["start api", "report api", "start docs", "report docs"]);
  const children = new Set(
    readIndex(shared.home)
      .filter((meta) => meta.parent === id)
      .map((meta) => meta.id),
  );
  expect(children.size).toBe(2);
  expect(shared.model.received("agent crew " + id)).toBe(true);
  expect(shared.model.received("Coordinate the spring harvest.")).toBe(true);
  expect(shared.model.received("Count all fruit by hand.")).toBe(true);
  expect(readFileSync(join(folder, "NOTES.md"), "utf8")).toBe("Do not replace.");
  const reports = readdirSync(join(folder, "reports")).map((name) =>
    readFileSync(join(folder, "reports", name), "utf8").trim(),
  );
  expect(reports.sort()).toEqual(["# api\n\nThere were 28 trees.", "# docs\n\nNotes complete."]);
  const errors = (await events()).filter((event) => event.type === "error");
  expect(JSON.stringify(errors)).toContain("unknown task");
  expect(JSON.stringify(errors)).toContain("exists already");
});

test("CLI-15: a button over the conversation answers the coordinator, and the pill then leads to the crew", async ({
  shared,
}) => {
  const { page, id } = await openCoordinator(shared);
  const crew = (...args: string[]) => run(shared, 0, "crew", id, ...args);
  expect(run(shared, 1, "crew", id, "gate", "--option", "!ls", "List them?")).toContain("do not start with");
  crew("gate", "--option", "Ship it", "--option", "Hold", "Release the harvest?");
  crew("task", "api", "Collect the harvest counts.");
  crew("task", "docs", "--after", "api", "Write the harvest notes.");
  const gate = chat(page).getByRole("group", { name: "Needs your decision" });
  await expect(gate).toContainText("Release the harvest?");
  await expect(gate.getByRole("button", { name: "Hold" })).toBeEnabled();
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "crew-gate.png") });
  await input(page).fill("An unsent note.");
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  shared.model.replies.push({ text: "Starting the crew." });
  shared.model.scriptChild("Collect the harvest counts.", { text: "There were 28 trees.", wait });
  shared.model.scriptChild("Write the harvest notes.", { text: "Notes complete." });
  try {
    await gate.getByRole("button", { name: "Ship it" }).click();
    await expect(gate).toHaveCount(0);
    await expect(prompts(page).last()).toContainText("Ship it");
    await expect(input(page)).toHaveValue("An unsent note.");
    const pill = chat(page).getByRole("button", { name: "Crew", exact: true });
    await expect(pill).toContainText("1 working · 1 queued", { timeout: 15000 });
    await pill.click();
    const tasks = chat(page).getByRole("region", { name: "Crew tasks" });
    await expect(tasks).toContainText("After api");
    if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "crew-tasks.png") });
    await tasks.getByRole("button", { name: "api" }).click();
    const child = readIndex(shared.home).find((meta) => meta.parent === id)?.id;
    await expect(chat(page)).toHaveAttribute("data-thread", String(child));
  } finally {
    release();
  }
});

test("EVT-07 CLI peer messages retain a separate sender and wait for the pending model response", async ({
  shared,
}) => {
  freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
  const { page, server } = await openSource(shared);
  const release = shared.model.pause({ text: "Orchard in progress." });
  try {
    await submit(page, "Check the orchard.");
    await expect(replies(page).last()).toContainText("Orchard in progress.");
    shared.model.replies.push({ text: "Peer received." });
    expect(run(shared, 0, "message", server.session, "Harvest message 956.")).toContain("Sent to session");
    expect(shared.model.requests).toHaveLength(2);
    await expect(chat(page)).not.toContainText("Harvest message 956.");
  } finally {
    release();
  }
  await expect(replies(page).last()).toContainText("Peer received.", { timeout: 15000 });
  const sender = chat(page).locator('[data-row="trigger"]').last();
  await expect(sender.getByRole("button", { name: /^peer agent message/ })).toHaveAttribute("aria-expanded", "false");
  await input(page).press("Control+o");
  await expect(sender).toContainText("Harvest message 956.");
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1))).toContain("It cannot approve anything");
});

test("AUTO-16 a stopped session holds peer messages until the user resumes work", async ({ shared }) => {
  const { page, id } = await openSource(shared);
  const release = shared.model.pause({ text: "Still counting." });
  try {
    await submit(page, "Count fruit.");
    await expect(replies(page).last()).toContainText("Still counting.");
    await input(page).press("Escape");
    await expect
      .poll(async () => (await transcriptOf(page, id)).records.findLast((r) => r.event.type === "turn_end")?.event)
      .toMatchObject({ stop_reason: "cancelled" });
  } finally {
    release();
  }
  shared.model.replies.push({ text: "Resumed counting." }, { text: "Peer received." });
  expect(run(shared, 0, "message", id, "Share fruit totals.")).toContain("Sent to session");
  await submit(page, "Resume the count.");
  await expect(replies(page).last()).toContainText("Peer received.", { timeout: 15000 });
  const messages = shared.model.requests.slice(-2).map((request) => JSON.stringify(request.messages));
  expect(messages[0]).toContain("Resume the count.");
  expect(messages[0]).not.toContain("Share fruit totals.");
  expect(messages[1]).toContain("Share fruit totals.");
  expect(messages[1]).toContain("not from the user");
});
