// CHAT-36: the agent asks for a secret in a card. What is typed goes to one private file; the agent, the transcript and
// everything else the app keeps on disk hold only that file's name.
import { spawnSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import { session, SOON } from "./agent-bridge";
import { expect, test } from "./app";

test.skip(process.platform === "win32", "the card saves private files on macOS and Linux only");

const SECRET = "pw-e2e-7f3c91-correct-horse";
/** The files under `home` that hold `text`, the browser's profile and session logs included. */
const holding = (home: string, text: string) =>
  spawnSync("grep", ["-rlaF", "--", text, home], { encoding: "utf8" }).stdout.trim().split("\n").filter(Boolean);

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
    expect([readFileSync(file, "utf8"), statSync(file).mode & 0o777]).toEqual([SECRET, 0o600]);
    expect(JSON.stringify(await asked)).not.toContain(SECRET);
    await expect(card).toHaveCount(0);
    await expect(page.getByRole("log", { name: "Thread" })).toContainText("Staging login · Saved securely");
  } finally {
    await app.quit();
  }
  const kept = holding(home, SECRET);
  expect(kept).toHaveLength(1);
  expect(kept[0]).toMatch(/\/secrets\/files\/[0-9a-f]{32}$/);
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
