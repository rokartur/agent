import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";
import type { ClientAccessView } from "../src/client-access-bindings";
import type { InvitationTicket, LinkResult } from "../src/linked-hosts-bindings";

function setup() {
  const home = newHome(),
    folder = join(home, "peach-workshop"),
    other = join(home, "plum");
  mkdirSync(folder);
  mkdirSync(other);
  execFileSync("git", ["init", "--quiet", "-b", "cherry-preview"], { cwd: folder });
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    {
      id: "one",
      title: "Inventory",
      cwd: folder,
      updated: 1,
      command,
      links: [
        ["pr", 6543],
        ["issue", 7711],
      ],
    },
    { id: "two", title: "Current conversation", cwd: other, updated: 3, command },
    { id: "three", title: "Confidential", cwd: other, updated: 2, command, private: true },
  ]);
  const user = (text: string) => ({ seq: 0, at: 1, event: { type: "user", text, attachments: [] } });
  seedSession(home, "one", [user("February citrus harvest window")]);
  seedSession(home, "two", [user("February citrus late harvest window")]);
  seedSession(home, "three", [user("Secret garden message")]);
  return home;
}

async function open(page: Page) {
  await page.keyboard.press("ControlOrMeta+k");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  const field = dialog.getByPlaceholder("Search commands, projects, and threads...");
  await expect(field).toBeFocused();
  return { dialog, field };
}

test("NAV-12: command search finds titles, projects, branches, PRs and exact messages without editing a draft", async ({
  launch,
}) => {
  const app = await launch(setup());
  const { page } = app;
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "two");
    const draft = chat.getByRole("textbox", { name: "Message", exact: true });
    await draft.fill("Keep my unsent note.");
    const { dialog, field } = await open(page);
    const sessions = dialog.getByRole("group", { name: "Threads", exact: true });
    for (const query of ["inventory", "peach-workshop", "CHERRY-preview", "#6543", "PR #6543"]) {
      await field.fill(query);
      await expect(sessions.getByRole("option", { name: /Inventory/ }), query).toBeVisible();
    }
    await field.fill("citrus");
    await expect(sessions.getByRole("option")).toHaveCount(2);
    await field.fill('"citrus harvest"');
    await expect(sessions.getByRole("option")).toHaveCount(1);
    await expect(sessions).toContainText("Inventory");
    await expect(draft).toHaveValue("Keep my unsent note.");
    await page.keyboard.press("ControlOrMeta+k");
    await expect(dialog).toHaveCount(0);
    await expect(draft).toHaveValue("Keep my unsent note.");
    await open(page);
    await field.fill('"citrus harvest"');
    await sessions.getByRole("option", { name: /Inventory/ }).click({ timeout: 6000 });
    await expect(chat).toHaveAttribute("data-thread", "one");
  } finally {
    await app.quit();
  }
});

test("NAV-12: read-only linked search opens a remote transcript without disclosing private sessions or restricted PRs", async ({
  launch,
}) => {
  const a = await launch(newHome());
  const b = await launch(setup());
  try {
    const local = ((await invoke(b.page, "client_access_enable", { enabled: true })) as ClientAccessView).local;
    expect(local).toMatch(/^http:\/\/127\.0\.0\.1:\d+$/);
    for (const app of [a, b]) await invoke(app.page, "linked_hosts_enable", { enabled: true });
    const access = "read-only",
      pr = "off";
    const ticket = (await invoke(b.page, "linked_hosts_invite", { label: "", access, pr })) as InvitationTicket;
    const link = (await invoke(a.page, "linked_hosts_link", {
      address: local,
      code: ticket.code,
      access,
      pr,
      back: null,
    })) as LinkResult;
    const raw = (await invoke(a.page, "linked_hosts_sessions", { id: link.linked.id })) as {
      sessions: { title: string; pull_requests?: string[] }[];
    };
    expect(raw.sessions.map((s) => s.title)).not.toContain("Confidential");
    expect(raw.sessions.find((s) => s.title === "Inventory")?.pull_requests).toBeUndefined();
    const { dialog, field } = await open(a.page);
    await field.fill("cherry-preview");
    await expect(dialog.getByRole("option", { name: /Inventory/ })).toBeVisible();
    await field.fill('"citrus harvest"');
    const hit = dialog.getByRole("option", { name: /Inventory/ });
    await expect(hit).toBeVisible();
    await hit.click();
    await expect(a.page.getByRole("dialog", { name: /Session on/ })).toContainText("February citrus harvest window");
  } finally {
    await a.quit();
    await b.quit();
  }
});

test("NAV-13 NAV-14: grouped actions, project and theme menus, Backspace and keyboard hints", async ({ launch }) => {
  const app = await launch(setup());
  const { page } = app;
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "two");
    const { dialog, field } = await open(page);
    // It opens to what is done most and the last threads. Typing searches the rest.
    for (const group of ["Actions", "Recent threads"])
      await expect(dialog.getByRole("group", { name: group, exact: true })).toBeVisible();
    await expect(dialog.getByRole("group")).toHaveCount(2);
    for (const [query, group] of [
      ["peach-workshop", "Projects"],
      ["Restart agent session", "Session actions"],
      ["Appearance", "Settings"],
      ["Grove", "Themes"],
      ["Forwarded ports", "Forwarded ports"],
    ] as const) {
      await field.fill(query);
      await expect(dialog.getByRole("group", { name: group, exact: true }), query).toBeVisible();
    }
    await field.fill("Pop out into window");
    const popout = dialog.getByRole("option", { name: /Pop out into window/ });
    await expect(popout).toBeDisabled();
    await expect(popout).toHaveAttribute("title", /Enable separate/);
    await field.press("Enter");
    await expect(field).toHaveValue("Pop out into window");
    await field.fill("peach-workshop");
    const project = dialog
      .getByRole("group", { name: "Projects", exact: true })
      .getByRole("option", { name: /peach-workshop/ });
    await expect(project).toBeVisible();
    await project.click();
    await expect(dialog.getByText("New session in project", { exact: true })).toBeVisible();
    await expect(dialog.getByText("Back", { exact: true })).toBeVisible();
    await page.keyboard.type("abc");
    await page.keyboard.press("Backspace");
    await expect(dialog.getByRole("combobox")).toHaveValue("ab");
    await dialog.getByRole("combobox").fill("");
    await page.keyboard.press("Backspace");
    await expect(field).toBeFocused();
    await field.fill("Choose a theme");
    await field.press("Enter");
    await expect(dialog.getByRole("option", { name: /Grove \(dark\)/ })).toBeVisible();
    await dialog.getByRole("option", { name: /Grove \(dark\)/ }).click();
    await expect(dialog).toHaveCount(0);
    await expect
      .poll(() =>
        page.evaluate(() => JSON.parse(localStorage.getItem("agent.appearance.v1") ?? "{}").settings?.darkTheme),
      )
      .toBe("grove");
  } finally {
    await app.quit();
  }
});
