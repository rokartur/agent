import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke } from "./app";
import { chat, input, openSource, replies } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

function repository(shared: Shared) {
  const { cwd, env, home } = shared;
  const bin = join(home, "bin");
  execFileSync("git", ["remote", "add", "origin", "https://github.com/example/orchard.git"], { cwd, env });
  execFileSync("rustc", ["e2e/fixtures/gh.rs", "-o", join(bin, process.platform === "win32" ? "gh.exe" : "gh")]);
  const older = { number: 7, title: "Sort pears", body: "Compare the fruit by weight.", state: "MERGED" };
  const linked = { number: 51, title: "Add plums", state: "OPEN" };
  const records: [string, unknown][] = [
    ["pr list --state all", [{ number: 120, title: "Pack pears" }, linked]],
    ["pr view 7", older],
    ["pr view 51", linked],
    ["pr diff 7", "diff --git a/fruit b/fruit\n@@ -1 +1 @@\n-pear\n+sorted_pear\n"],
    ["api graphql", {}],
  ];
  writeFileSync(join(bin, "commands"), records.map(([key]) => key).join("\n"));
  records.forEach(([, value], i) =>
    writeFileSync(join(bin, `answer-${i}`), typeof value === "string" ? value : JSON.stringify(value)),
  );
}

test("CHAT-28: # ranks linked PRs, finds a number or title, and sends the selected document once", async ({
  shared,
}) => {
  repository(shared);
  const { page, id } = await openSource(shared);
  for (const number of [7, 51]) await invoke(page, "link_session", { id, kind: "pull_requests", number });
  const field = input(page);
  const list = page.getByRole("listbox", { name: "Pull requests" });
  const options = list.getByRole("option");
  const search = async (token: string) => {
    await field.fill("");
    await field.pressSequentially("Review " + token);
  };
  await search("#");
  await expect(options).toHaveCount(3);
  await expect(options.nth(0)).toContainText("Linked");
  await expect(options.nth(1)).toContainText("Linked");
  await expect(options.nth(2)).toContainText("Pack pears");
  await search("#120");
  await expect(options).toHaveCount(1);
  await expect(options.first()).toContainText("Pack pears");
  await search("#pears");
  await expect(options).toHaveCount(2);
  await expect(options.first()).toContainText("Sort pears");
  await field.press("Tab");
  await expect(field).toHaveValue("Review #7 ");
  const attachment = chat(page).locator('[data-slot="attachment"][data-state="done"]');
  await expect(attachment).toHaveCount(1);
  await expect(attachment).toContainText("pull-request-7.md");
  shared.model.replies.push({ text: "Reviewed the change." });
  await field.press("Enter");
  await expect(replies(page).last()).toContainText("Reviewed the change.");
  const content = JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1)?.content);
  expect(content).toContain("Review #7");
  expect(content).toContain("# Pull request #7: Sort pears");
  expect(content).toContain("Compare the fruit by weight.");
  expect(content.split("+sorted_pear")).toHaveLength(2);
});

test("CHAT-28: # explains why a repository without a remote cannot list PRs", async ({ shared }) => {
  const { page } = await openSource(shared);
  const field = input(page);
  await field.pressSequentially("#");
  await expect(page.getByText("Pull requests are not available for this project.", { exact: true })).toBeVisible();
  await expect(page.getByRole("option")).toHaveCount(0);
  await field.press("Escape");
  await expect(field).toHaveValue("#");
  expect(shared.model.requests).toHaveLength(1);
});
