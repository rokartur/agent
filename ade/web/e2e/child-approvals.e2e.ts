import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { appearanceAgent, answers, PERMISSION } from "./appearance-agent";

test("CHAT-40: equal request ids in two children resolve independently from the parent", async ({ launch }) => {
  const home = newHome();
  const child = (id: string, title: string) => ({
    id,
    title,
    parent: "parent",
    max_mode: "plan",
    cwd: home,
    updated: 1,
    command: appearanceAgent(join(home, id), true),
  });
  seedIndex(home, [
    { id: "parent", title: "Parent", cwd: home, updated: 8, command: appearanceAgent(home, true) },
    child("alpha", "Inspector"),
    child("beta", "Reviewer"),
  ]);
  const { page, quit } = await launch(home);
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "parent");
    const prompt = page.getByRole("textbox", { name: "Message", exact: true });
    await prompt.fill("Keep my parent draft");
    await invoke(page, "send_prompt", { id: "parent", text: "ready", attachments: [] });
    const turns = Promise.all(
      ["alpha", "beta"].map((id) => invoke(page, "send_prompt", { id, text: "ask-permission", attachments: [] })),
    );
    void turns.catch(() => {});
    const group = chat.getByRole("region", { name: "Subagent approvals" });
    const card = (name: string) => group.getByRole("group", { name: name + " · " + PERMISSION.title, exact: true });
    await expect(card("Inspector")).toBeVisible();
    await expect(card("Reviewer")).toBeVisible();
    const pending = async (parent: string) =>
      (await invoke(page, "child_approvals", { parent })) as { child: string; token: string }[];
    const requests = await pending("parent");
    expect(requests.map((r) => r.child)).toEqual(["alpha", "beta"]);
    expect(await pending("alpha")).toEqual([]);
    const token = requests[0].token;
    for (const [parent, child, option] of [
      ["parent", "beta", "allow"],
      ["beta", "alpha", "allow"],
      ["parent", "alpha", "unoffered"],
    ]) {
      await expect(invoke(page, "answer_child_approval", { parent, child, token, option })).rejects.toThrow();
    }
    const seen = (id: string) => answers(join(home, id)).map((a) => a.result);
    expect(seen("alpha")).toEqual([]);
    expect(seen("beta")).toEqual([]);
    await card("Reviewer").getByRole("button", { name: "Reject", exact: true }).click();
    await expect.poll(() => seen("beta")).toEqual([{ outcome: { outcome: "selected", optionId: "reject" } }]);
    await expect(card("Reviewer")).toHaveCount(0);
    await expect(card("Inspector")).toBeVisible();
    expect(seen("alpha")).toEqual([]);
    await card("Inspector").getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => seen("alpha")).toEqual([{ outcome: { outcome: "selected", optionId: "allow" } }]);
    await turns;
    await expect(group).toHaveCount(0);
    await expect(prompt).toHaveValue("Keep my parent draft");
    await expect(
      invoke(page, "answer_child_approval", { parent: "parent", child: "alpha", token, option: "allow" }),
    ).rejects.toThrow();
  } finally {
    await quit();
  }
});

test("CHAT-40: an answer in the child's own thread removes the parent's card", async ({ launch }) => {
  const home = newHome();
  const childHome = join(home, "child");
  seedIndex(home, [
    { id: "parent", title: "Parent", cwd: home, updated: 8, command: appearanceAgent(home, true) },
    {
      id: "alpha",
      title: "Inspector",
      parent: "parent",
      max_mode: "plan",
      cwd: home,
      command: appearanceAgent(childHome, true),
    },
  ]);
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "parent");
    // The app refuses a child's prompt until the parent's agent has named its mode.
    await invoke(page, "send_prompt", { id: "parent", text: "ready", attachments: [] });
    const turn = invoke(page, "send_prompt", { id: "alpha", text: "ask-permission", attachments: [] });
    void turn.catch(() => {});
    const group = page.getByRole("region", { name: "Subagent approvals" });
    await expect(group.getByRole("group", { name: "Inspector · " + PERMISSION.title, exact: true })).toBeVisible();
    // The command the child's own thread sends.
    const outcome = { outcome: "selected", optionId: "allow" };
    await invoke(page, "answer", { id: "alpha", request: "appearance-1", answer: { outcome } });
    await expect(group).toHaveCount(0);
    await turn;
    expect(answers(childHome).map((a) => a.result)).toEqual([{ outcome }]);
  } finally {
    await quit();
  }
});
