// CHAT-93: the user adds a secret to a message. The value goes to one private file; the draft, the agent, the session's
// log and everything else the app keeps on disk hold only that file's name.
import type { Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { session, SOON } from "./agent-bridge";
import { expect, invoke, newHome, readSession, seedIndex, test } from "./app";
import { addMenu, removeFakeTools } from "./media-fixtures";
import { holding, ownerOnly } from "./secret-files";
import { dialog, input, openSource, prompts, replies } from "./serve-command-fixture";
import { test as serveTest } from "./serve-fixture";
import { mac, security, toolPath, voiceHome, voiceTools, win } from "./voice-fixtures";

test.afterEach(removeFakeTools);

const [FIRST, SECOND, THIRD] = ["pw-e2e-first-horse", "pw-e2e-second-battery", "pw-e2e-third-staple"] as const;
const KEY = "sk-" + "SyntheticTestOnly1".repeat(3);
const chips = (page: Page) => page.getByRole("list", { name: "Secrets", exact: true }).getByRole("listitem");
const field = (page: Page, title: string, label: string) => dialog(page, title).getByLabel(label, { exact: true });
/** The private files the draft names, in order. */
const files = async (page: Page) =>
  [...(await input(page).inputValue()).matchAll(/\(saved in `([^`]+[\\/]secrets[\\/]files[\\/][0-9a-f]{32})`/g)].map(
    ([, path]) => path!,
  );

test("CHAT-93: a secret is added from the menu and by /secret, changed, removed and sent as a file's name", async ({
  launch,
}) => {
  const home = newHome();
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "s", title: "Deploy", cwd: home, updated: 1, command }]);
  const { page, quit } = await launch(home);
  let kept = "";
  try {
    const message = input(page);
    await message.pressSequentially("Deploy with ");
    await addMenu(page, "Add secret");
    const [name, value] = [field(page, "Add secret", "Name"), field(page, "Add secret", "Value")];
    await expect(name).toBeFocused();
    await expect(dialog(page, "Add secret").getByRole("button", { name: "1Password" })).toHaveCount(0);
    await value.fill(FIRST);
    await expect(value).toHaveAttribute("type", "password");
    await expect(value).not.toHaveAttribute("value");
    await dialog(page, "Add secret").getByRole("button", { name: "Show Value" }).click();
    await expect(value).toHaveAttribute("type", "text");
    const alert = dialog(page, "Add secret").getByRole("alert");
    for (const [typed, problem] of [
      ["2fast", "Use a variable name"],
      [KEY, "Put the secret in the value field"],
      [FIRST, "Put the secret in the value field"],
    ] as const) {
      await name.fill(typed);
      await name.press("Enter");
      await expect(alert).toContainText(problem);
    }
    await name.fill("DEPLOY_TOKEN");
    await value.press("ControlOrMeta+Enter");
    await expect(dialog(page, "Add secret")).toHaveCount(0);
    await expect(message).toHaveValue(/^Deploy with DEPLOY_TOKEN \(saved in `.+`; read it .+ never print it\) $/);
    await expect(chips(page)).toHaveText(["DEPLOY_TOKEN"]);

    // In the middle of the message, by the menu's row and by the whole word.
    await expect(message).toBeFocused();
    await page.keyboard.type("to staging, log in with /sec");
    await expect(page.getByRole("listbox", { name: "Commands" }).getByRole("option")).toContainText("/secret");
    await page.keyboard.press("Enter");
    await expect(name).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(dialog(page, "Add secret")).toHaveCount(0);
    await expect(message).toBeFocused();
    await expect(message).toHaveValue(/ never print it\) to staging, log in with $/);
    await page.keyboard.type("/secret");
    await page.keyboard.press("Enter");
    await name.fill("PASSWORD");
    await name.press("Enter");
    await expect(alert).toContainText("Enter the Value");
    await value.fill(SECOND);
    await value.press("Enter");
    await expect(chips(page)).toHaveText(["DEPLOY_TOKEN", "PASSWORD"]);
    const [first, second] = (await files(page)) as [string, string];
    expect([readFileSync(first, "utf8"), readFileSync(second, "utf8")]).toEqual([FIRST, SECOND]);

    // Another name keeps the file, another value replaces it.
    await chips(page).first().getByRole("button", { name: "Change secret DEPLOY_TOKEN" }).click();
    await expect(field(page, "Change secret", "Name")).toHaveValue("DEPLOY_TOKEN");
    await field(page, "Change secret", "Name").fill("STAGING_TOKEN");
    await field(page, "Change secret", "Name").press("Enter");
    await expect(chips(page)).toHaveText(["STAGING_TOKEN", "PASSWORD"]);
    expect(await files(page)).toEqual([first, second]);
    await chips(page).first().getByRole("button", { name: "Change secret STAGING_TOKEN" }).click();
    await field(page, "Change secret", "Value (optional)").fill(THIRD);
    await dialog(page, "Change secret").getByRole("button", { name: "Save" }).click();
    await expect(dialog(page, "Change secret")).toHaveCount(0);
    kept = (await files(page))[0]!;
    expect([readFileSync(kept, "utf8"), ownerOnly(kept)]).toEqual([THIRD, true]);
    await expect.poll(() => existsSync(first)).toBe(false);

    await chips(page).last().getByRole("button", { name: "Remove secret PASSWORD" }).click();
    await expect(chips(page)).toHaveText(["STAGING_TOKEN"]);
    await expect.poll(() => existsSync(second)).toBe(false);
    await message.press("ControlOrMeta+z");
    expect(await files(page), "undo brings back no line without its file").toEqual([kept]);

    await message.press("Enter");
    await expect(prompts(page).last()).toContainText("STAGING_TOKEN (saved in ");
    await expect(message).toHaveValue("");
    await expect(chips(page)).toHaveCount(0);

    // The agent may still read what a sent message named, so the chip of the recalled prompt leaves the file.
    await message.press("ArrowUp");
    await chips(page).getByRole("button", { name: "Remove secret STAGING_TOKEN" }).click();
    await expect(chips(page)).toHaveCount(0);
    await message.fill("");

    // The word alone opens the dialog from the send button too, and nothing is sent.
    await message.pressSequentially("/secret");
    await page.getByRole("button", { name: "Send message", exact: true }).click();
    await expect(name).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(prompts(page)).toHaveCount(1);
  } finally {
    await quit();
  }
  expect(JSON.stringify(readSession(home, "s"))).toContain(basename(kept));
  expect([holding(home, FIRST), holding(home, SECOND), holding(home, THIRD)]).toEqual([[], [], [kept]]);
});

test("CHAT-93: a 1Password reference is read on this computer and only the file's name joins the message", async ({
  launch,
}) => {
  const { app, home, page } = await session(launch, "default", { T3CODE_FEATURE_FLAGS: "secret_providers" });
  let file = "";
  try {
    await invoke(page, "secret_provider", { request: { action: "save", mode: "desktop" } });
    // The command works while a turn runs too.
    await input(page).pressSequentially("/secret");
    await input(page).press("Enter");
    const adding = dialog(page, "Add secret");
    await adding.getByRole("button", { name: "1Password", exact: true }).click(SOON);
    await field(page, "Add secret", "Name").fill("API_TOKEN");
    const reference = field(page, "Add secret", "1Password reference");
    await expect(reference).toHaveAttribute("placeholder", "op://vault/item/field");
    // What 1Password does not have keeps the dialog open, with the reference to correct.
    await reference.fill("op://Work/Agent/missing");
    await reference.press("Enter");
    await expect(adding.getByRole("alert")).toContainText("Unlock 1Password");
    await reference.fill("op://Work/Agent/field");
    await reference.press("Enter");
    await expect(chips(page)).toHaveText(["API_TOKEN"], SOON);
    file = (await files(page))[0]!;
    expect([readFileSync(file, "utf8"), ownerOnly(file)]).toEqual(["pw-e2e-from-1password", true]);
  } finally {
    await app.quit();
  }
  // `bin` holds what the fake 1Password answers with.
  const found = holding(home, "pw-e2e-from-1password").filter((path) => !path.startsWith(join(home, "bin")));
  expect(found).toEqual([file]);
});

serveTest("CHAT-93: an Agent session and its model get only the name of the file", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const { model } = shared;
  model.replies.push({ text: "Deployed." });
  await input(page).pressSequentially("Deploy with /secret");
  await input(page).press("Enter");
  await field(page, "Add secret", "Name").fill("DEPLOY_TOKEN");
  await field(page, "Add secret", "Value").fill(FIRST);
  await field(page, "Add secret", "Value").press("Enter");
  await expect(chips(page)).toHaveText(["DEPLOY_TOKEN"]);
  const file = (await files(page))[0]!;
  await input(page).press("Enter");
  await expect(replies(page).last()).toContainText("Deployed.", SOON);
  expect(JSON.stringify(server.history())).toContain(basename(file));
  expect([model.received(basename(file)), model.received(FIRST)]).toEqual([true, false]);
  await shared.stop();
  expect(holding(shared.home, FIRST)).toEqual([file]);
});

// On Linux the store is a stand-in `secret-tool`; elsewhere the item is written by the system's own tool.
test("CHAT-93: the value can come from the system's own store", async ({ launch }) => {
  test.skip(win && !process.env.CI, "Credential Manager is the user's own, whatever the home.");
  const [home, item] = [voiceHome(), "ade-e2e-deploy-key"];
  let [store, label, env] = ["Keychain", "Keychain service", {}];
  if (mac) {
    expect(security(home, "add-generic-password", "-a", "ann", "-s", item, "-w", FIRST).status).toBe(0);
  } else if (win) {
    [store, label] = ["Credential Manager", "Credential name"];
    expect(spawnSync("cmdkey", ["/generic:" + item, "/user:ann", "/pass:" + FIRST]).status).toBe(0);
  } else {
    [store, label, env] = ["Keyring", "Keyring service", { PATH: toolPath(voiceTools().dir) }];
    mkdirSync(join(home, "test-keyring"));
    writeFileSync(join(home, "test-keyring", item), FIRST);
  }
  const { page, quit } = await launch(home, env);
  try {
    await addMenu(page, "Add secret");
    const adding = dialog(page, "Add secret");
    await adding.getByRole("button", { name: store, exact: true }).click();
    await field(page, "Add secret", "Name").fill("DEPLOY_KEY");
    const service = field(page, "Add secret", label);
    await service.fill("ade-e2e-no-such-item");
    await service.press("Enter");
    await expect(adding.getByRole("alert")).toContainText("Cannot read the secret for DEPLOY_KEY");
    await service.fill(item);
    await service.press("Enter");
    await expect(chips(page)).toHaveText(["DEPLOY_KEY"], SOON);
    expect(readFileSync((await files(page))[0]!, "utf8")).toBe(FIRST);
  } finally {
    await quit();
    if (win) spawnSync("cmdkey", ["/delete:" + item]);
  }
});
