import { openSource as openByProject } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";
import { invoke, readIndex } from "./app";
import { byAttention } from "./sidebar-helpers";

const openSource = async (...args: Parameters<typeof openByProject>) => {
  const opened = await openByProject(...args);
  await byAttention(opened.page);
  return opened;
};

test("WIN-68 a new conversation on the branch of a private server stays private", async ({ shared }) => {
  const { page, id } = await openSource(shared, { noSession: true });
  await page.getByRole("button", { name: /^Thread actions for / }).click();
  await page.getByRole("menuitem", { name: "New thread on main", exact: true }).click();
  const chat = page.getByTestId("chat");
  await expect(chat).not.toHaveAttribute("data-thread", id);
  await expect(chat).toHaveAttribute("data-thread", /.+/);
  const next = (await chat.getAttribute("data-thread"))!;
  const sessions = (await invoke(page, "sessions")) as { id: string; private?: boolean; command: string[] }[];
  const created = sessions.find((session) => session.id === next);
  expect(created?.private).toBe(true);
  expect(created?.command).toContain("--no-session");
  expect(readIndex(shared.home).some((r) => r.id === next)).toBe(false);
  await expect(chat).not.toContainText("Original answer.");
});
