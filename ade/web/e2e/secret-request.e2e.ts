// CHAT-36: the agent asks for a secret in a card. What is typed goes to one private file; the agent, the transcript and
// everything else the app keeps on disk hold only that file's name.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { session, SOON, trust } from "./agent-bridge";
import { expect, invoke, test } from "./app";
import { chat, openSource, replies, submit } from "./serve-command-fixture";
import { test as serveTest } from "./serve-fixture";

const SECRET = "pw-e2e-7f3c91-correct-horse";
const KEPT = /[\\/]secrets[\\/]files[\\/][0-9a-f]{32}$/;
/** The files under `home` that hold `text`, the browser's profile and session logs included; its databases use UTF-16. */
function holding(home: string, text: string): string[] {
  const forms = [Buffer.from(text), Buffer.from(text, "utf16le")];
  return readdirSync(home, { withFileTypes: true }).flatMap((entry) => {
    const path = join(home, entry.name);
    if (entry.isDirectory()) return holding(path, text);
    if (!entry.isFile()) return [];
    const bytes = readFileSync(path);
    return forms.some((form) => bytes.includes(form)) ? [path] : [];
  });
}
/** Windows has no mode: `pasted_keys.rs` checks the file's access list there. */
const ownerOnly = (file: string) => process.platform === "win32" || (statSync(file).mode & 0o777) === 0o600;

test("CHAT-36: typed values go to private files and nowhere else", async ({ launch }) => {
  const { app, home, page, request, call } = await session(launch, "default");
  try {
    const { tools } = (await request("tools/list", {})) as { tools: { name: string }[] };
    expect(tools.map(({ name }) => name)).toContain("request_secret");
    const asked = call("request_secret", {
      label: "Staging login",
      reason: "To open the staging dashboard.",
      url: "https://staging.example.com/keys",
      fields: [
        { name: "email", label: "Email", secret: false },
        { name: "password", label: "Password" },
        { name: "code", label: "Code", optional: true },
      ],
    });
    const card = page.getByRole("form", { name: "Staging login" });
    await expect(card).toContainText("To open the staging dashboard.", SOON);
    await expect(card).toContainText("never saved in the conversation");
    await expect(card.getByRole("link", { name: "Open staging.example.com" })).toBeVisible();
    const save = card.getByRole("button", { name: "Save securely" });
    const password = card.getByLabel("Password", { exact: true });
    await card.getByLabel("Email", { exact: true }).fill("ann@staging.example");
    await expect(save).toBeDisabled();
    await password.fill(SECRET);
    await expect(password).toHaveAttribute("type", "password");
    await expect(password).not.toHaveAttribute("value");
    await card.getByRole("button", { name: "Show Password" }).click();
    await expect(password).toHaveAttribute("type", "text");
    await expect(password).toHaveValue(SECRET);
    await save.click();
    const structuredContent = (await asked).structuredContent as { status: string; files: Record<string, string> };
    expect(structuredContent.status).toBe("saved");
    expect(Object.keys(structuredContent.files).sort()).toEqual(["email", "password"]);
    const file = structuredContent.files.password!;
    expect([readFileSync(file, "utf8"), ownerOnly(file)]).toEqual([SECRET, true]);
    expect(JSON.stringify(await asked)).not.toContain(SECRET);
    await expect(card).toHaveCount(0);
    await expect(page.getByRole("log", { name: "Thread" })).toContainText("Staging login · Saved securely");
  } finally {
    await app.quit();
  }
  const kept = holding(home, SECRET);
  expect(kept).toHaveLength(1);
  expect(kept[0]).toMatch(KEPT);
  expect(holding(home, "ann@staging.example")).toHaveLength(1);
});

test("CHAT-36: a card can be declined, filled by a pasted key, left to time out and stopped", async ({ launch }) => {
  const { app, page, call } = await session(launch, "default");
  try {
    const card = page.getByRole("form", { name: "API token" });
    const ask = (more = {}) => call("request_secret", { label: "API token", reason: "To deploy.", ...more });
    const status = async (asked: ReturnType<typeof ask>) => (await asked).structuredContent?.status;

    const declined = ask();
    await card.getByRole("button", { name: "Decline" }).click(SOON);
    expect(await status(declined)).toBe("declined");
    await expect(card).toHaveCount(0);

    const pasted = ask();
    await expect(card).toBeVisible(SOON);
    const key = "ghp_FAKEfakeFAKEfakeFAKE0123456789abcd";
    await page.getByRole("textbox", { name: "Message", exact: true }).evaluate((field, key) => {
      const data = new DataTransfer();
      data.setData("text/plain", key);
      field.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, key);
    await expect(card.getByLabel("API token", { exact: true })).toHaveValue(key);
    await expect(page.getByRole("dialog", { name: "Secure pasted keys" })).toHaveCount(0);
    await card.getByLabel("API token", { exact: true }).press("Enter");
    const saved = (await pasted).structuredContent as { status: string; file: string };
    expect([saved.status, readFileSync(saved.file, "utf8")]).toEqual(["saved", key]);

    expect(await status(ask({ timeoutMs: 1500 }))).toBe("timed_out");
    await expect(card).toHaveCount(0);

    // A value the user pasted earlier needs no card.
    const given = (await ask({ value: "from-the-chat" })).structuredContent as { file: string };
    expect(readFileSync(given.file, "utf8")).toBe("from-the-chat");

    const stopped = ask();
    await expect(card).toBeVisible(SOON);
    await page.getByRole("button", { name: "Stop", exact: true }).click();
    expect(await status(stopped)).toBe("cancelled");
    await expect(card).toHaveCount(0);
  } finally {
    await app.quit();
  }
});

test("CHAT-36: a 1Password reference is read on this computer and only the file's name comes back", async ({
  launch,
}) => {
  const value = "pw-e2e-from-1password";
  const { app, home, page, call } = await session(launch, "default", { T3CODE_FEATURE_FLAGS: "secret_providers" });
  let file = "";
  try {
    await invoke(page, "secret_provider", { request: { action: "save", mode: "desktop" } });
    const asked = call("request_secret", { label: "API token", reason: "To deploy." });
    const card = page.getByRole("form", { name: "API token" });
    await card.getByRole("button", { name: "Use 1Password" }).click(SOON);
    const field = card.getByLabel("API token", { exact: true });
    await expect(field).toHaveAttribute("placeholder", "op://vault/item/field");
    // What 1Password does not have keeps the card open, with the reference to correct.
    await field.fill("op://Work/Agent/missing");
    await card.getByRole("button", { name: "Save securely" }).click();
    await expect(card.getByRole("alert")).toContainText("Unlock 1Password");
    await expect(field).toHaveValue("op://Work/Agent/missing");
    await field.fill("op://Work/Agent/field");
    await card.getByRole("button", { name: "Save securely" }).click();
    const answer = await asked;
    file = (answer.structuredContent as { file: string }).file;
    expect([readFileSync(file, "utf8"), ownerOnly(file)]).toEqual([value, true]);
    expect(JSON.stringify(answer)).not.toContain(value);
    await expect(card).toHaveCount(0);
  } finally {
    await app.quit();
  }
  // `bin` holds what the fake 1Password answers with.
  expect(holding(home, value).filter((path) => !path.startsWith(join(home, "bin")))).toEqual([file]);
});

serveTest("CHAT-36: an Agent session asks for a secret in the same card", async ({ shared }) => {
  trust(shared.home, shared.cwd);
  const { page, server } = await openSource(shared);
  const { model } = shared;
  const name = "mcp__ade-pull-requests__request_secret";
  model.replies.push(
    { tool: { id: "ask-secret", name, input: { label: "Deploy token", reason: "To deploy." } } },
    { text: "Saved it." },
  );
  await submit(page, "Deploy this.");
  const card = page.getByRole("form", { name: "Deploy token" });
  const own = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(own.or(card)).toBeVisible(SOON);
  expect(model.requests.at(-1)!.tools).toContainEqual(expect.objectContaining({ name }));
  if (await own.isVisible()) await own.click();
  await card.getByLabel("Deploy token", { exact: true }).fill(SECRET, SOON);
  await card.getByRole("button", { name: "Save securely" }).click();
  await expect(replies(page).last()).toContainText("Saved it.", SOON);
  await expect(card).toHaveCount(0);
  expect(JSON.stringify(server.history())).toContain("Read it only inside a command");
  expect(model.received(SECRET)).toBe(false);
  await shared.stop();
  const kept = holding(shared.home, SECRET);
  expect(kept).toHaveLength(1);
  expect(kept[0]).toMatch(KEPT);
});
