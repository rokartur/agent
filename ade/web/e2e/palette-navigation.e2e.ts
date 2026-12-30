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
