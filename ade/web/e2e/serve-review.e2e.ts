import AxeBuilder from "@axe-core/playwright";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { workspaceViewport } from "./app";
import {
  capture,
  chat,
  checkPrivatePanel,
  dialog,
  input,
  openSource,
  prompts,
  replies,
  submit,
} from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

type Source = Awaited<ReturnType<typeof openSource>>;

function changes({ cwd, env }: Shared) {
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Local Fixture", "-c", "user.email=local@example.invalid", ...args], {
      cwd,
      env,
      encoding: "utf8",
    }).trim();
  writeFileSync(join(cwd, "REVIEW.md"), "Check for duplicate pear entries.\n");
  const path = join(cwd, "harvest.txt");
  writeFileSync(path, "Pear\n");
  git("add", "--", "REVIEW.md", "harvest.txt");
  git("commit", "-qm", "Initial ledger");
  git("branch", "stable");
  writeFileSync(path, "Pear\nPlum\n");
  git("commit", "-qam", "Collect plums");
  writeFileSync(path, "Pear\nPlum\nPear\n");
  return git;
}

async function reviewActions({ page }: Source) {
  const diff = page.getByTestId("diff");
  if (!(await diff.isVisible())) await page.keyboard.press("ControlOrMeta+d");
  await expect(diff).toBeInViewport();
  const trigger = diff.getByRole("button", { name: "Eval Builder" });
  const run = async (reviewer: boolean) => {
    await trigger.click();
    const option = page.getByRole("menuitem", {
      name: reviewer ? "Run /eval-builder reviewer (auto-mode)" : "Run /eval-builder (code review)",
    });
    await expect(option).toBeVisible();
    if (!reviewer) await capture(page, "eval-builder-menu");
    await option.click();
    await expect(option).toHaveCount(0);
  };
  return { diff, run };
}

test("/git follows edits across repositories and worktrees without changing the session", async ({ shared }) => {
  const { home, cwd, model } = shared;
  const git = changes(shared);
  const { page, server, id } = await openSource(shared);
  const before = server.history();
  const linked = join(home, "pear worktree");
  git("worktree", "add", "-q", "-b", "picking", linked);
  const nested = join(cwd, "tools", "scales");
  mkdirSync(nested, { recursive: true });
  git("-C", nested, "init", "-q", "-b", "calibrate");
  git("-C", nested, "commit", "-qm", "Empty set", "--allow-empty");
  const privateFile = process.platform === "win32" ? "orchard lot.txt" : 'orchard "lot".txt';
  writeFileSync(join(linked, privateFile), "Private worktree record.\n");
  const weight = join(nested, "weight.txt");
  writeFileSync(weight, "Private calibration record.\n");
  await submit(page, "/git ");
  const panel = dialog(page, "/git");
  await expect(panel).toBeVisible();
  const tree = panel.getByRole("tree", { name: "Repositories and worktrees" });
  const main = tree.getByRole("treeitem", { name: /\bmain\b/ });
  const current = tree.getByRole("treeitem", { name: /harvest\.txt/ });
  const preview = panel.getByRole("region", { name: /^Diff for / });
  await expect(tree).toBeFocused();
  await expect(main).toHaveAttribute("aria-expanded", "true");
  await expect(tree.getByRole("treeitem", { name: /picking.*worktree/i })).toBeVisible();
  await expect(tree.getByRole("treeitem", { name: /scales.*calibrate/i })).toBeVisible();
  await tree.press("Home");
  await tree.press("ArrowLeft");
  await expect(main).toHaveAttribute("aria-expanded", "false");
  await expect(current).toHaveCount(0);
  await tree.press("ArrowRight");
  await expect(main).toHaveAttribute("aria-expanded", "true");
  await tree.press("ArrowDown");
  await expect(current).toHaveAttribute("aria-selected", "true");
  await tree.press("Enter");
  await expect(preview).toContainText("+Pear");
  await capture(page, "git-sidebar");
  writeFileSync(join(cwd, "harvest.txt"), "Pear\nPlum\nFresh pear.\n" + "Basket\n".repeat(160));
  await expect(preview).toContainText("+Fresh pear.");
  await expect(current).toHaveAttribute("aria-selected", "true");
  const scroll = () => preview.locator("pre").evaluate((pre) => pre.scrollTop);
  await page.keyboard.press("PageDown");
  await expect.poll(scroll).toBeGreaterThan(0);
  await page.keyboard.press("PageUp");
  await expect.poll(scroll).toBe(0);
  await tree.press("Escape");
  await expect(preview).toHaveCount(0);
  await expect(tree).toBeFocused();
  await tree.getByRole("treeitem", { name: new RegExp(privateFile) }).click();
  await expect(preview).toContainText("+Private worktree record.");
  await tree.press("End");
  await expect(preview).toContainText("+Private calibration record.");
  await expect(preview).not.toContainText("Private worktree record.");
  const { violations } = await new AxeBuilder({ page })
    .include('[data-testid="session-git"]')
    .setLegacyMode()
    .analyze();
  expect(violations).toEqual([]);
  unlinkSync(weight);
  // The list is read again after 20 times what the last read took: longer on a slow machine.
  await expect(tree.getByRole("treeitem", { name: /weight\.txt/ })).toHaveCount(0, { timeout: 30_000 });
  await expect(preview).toHaveCount(0);
  await expect(tree.getByRole("treeitem", { name: /scales.*clean/i })).toBeVisible();
  await tree.dispatchEvent("keydown", { key: "q", code: "KeyQ", isComposing: true });
  await tree.dispatchEvent("keyup", { key: "q", code: "KeyQ" });
  await expect(panel).toBeVisible();
  await tree.press("ArrowUp");
  await tree.press("Home");
  await tree.press("ArrowDown");
  await tree.press("ArrowDown");
  await tree.press("ArrowUp");
  await expect(current).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
  await expect(preview).toContainText("+Fresh pear.");
  await page.keyboard.press("Escape");
  await expect(preview).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toBeFocused();
  await submit(page, "/git ");
  await expect(tree).toBeFocused();
  await tree.press("q");
  await expect(panel).toHaveCount(0);
  await expect(input(page)).toBeFocused();
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  const terminal = server.terminal;
  terminal.prompt("/git ");
  await expect.poll(terminal.screen).toContain("q close");
  await expect.poll(terminal.screen).toContain("harvest.txt");
  terminal.key("Home");
  terminal.key("Left");
  await expect.poll(terminal.screen).toContain("▸");
  terminal.key("Right");
  terminal.key("Down");
  terminal.key("Enter");
  await expect.poll(terminal.screen).toContain("Fresh pear.");
  terminal.send({ input: { type: "key", char: "q", mods: 0, state: 0, kind: "press" } });
  expect(server.history()).toEqual(before);
  await checkPrivatePanel(
    shared,
    page,
    server.session,
    ["Private worktree record.", "Private calibration record.", "Fresh pear."],
    server.observer.lines,
  );
  expect(model.requests).toHaveLength(1);
  expect(git("branch", "--show-current")).toBe("main");
  expect(git("-C", linked, "branch", "--show-current")).toBe("picking");
});

test("Diff toolbar controls remain visible and reachable at both panel widths", async ({ shared }) => {
  changes(shared);
  const source = await openSource(shared);
  const { page } = source;
  for (const width of [1100, 720] as const) {
    await workspaceViewport(page, width);
    const { diff } = await reviewActions(source);
    const options = diff.getByRole("button", { name: "View options", exact: true });
    const toolbar = diff.locator("[data-slot=diff-review-toolbar]");
    await expect(options).toBeVisible();
    await capture(page, "review-toolbar");
    await expect
      .poll(() =>
        toolbar.evaluate((element) => {
          const bounds = element.getBoundingClientRect();
          const visible = Array.from(element.querySelectorAll("button")).filter(
            (button) => button.getClientRects().length,
          );
          return visible.flatMap((button) => {
            const rect = button.getBoundingClientRect();
            return rect.left < bounds.left - 0.5 ||
              rect.right > bounds.right + 0.5 ||
              rect.right > window.innerWidth + 0.5 ||
              rect.top < bounds.top - 0.5 ||
              rect.bottom > bounds.bottom + 0.5
              ? [button.ariaLabel ?? button.textContent]
              : [];
          });
        }),
      )
      .toEqual([]);
    await expect(options).toBeInViewport({ ratio: 0.99 });
    await options.click();
    await expect(page.getByRole("menu")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(options).toBeFocused();
    await expect(diff.getByRole("button", { name: "Review changes", exact: true })).toBeInViewport({ ratio: 0.99 });
  }
  expect(shared.model.requests).toHaveLength(1);
});

test("Review changes starts a code review from the Diff toolbar and keeps the editor draft", async ({ shared }) => {
  const git = changes(shared);
  const linked = join(shared.home, "worktree");
  git("worktree", "add", "-q", "-b", "picking", linked);
  writeFileSync(join(linked, "new.txt"), "New file.\n");
  const source = await openSource(shared);
  const { page } = source;
  await input(page).fill("Pending local note.");
  const { diff } = await reviewActions(source);
  const review = diff.getByRole("button", { name: "Review changes", exact: true });
  const checkout = diff.getByRole("combobox", { name: "Repository checkout" });
  await expect(checkout).toBeVisible();
  const original = await checkout.inputValue();
  await checkout.selectOption({ index: 1 });
  await expect(diff.locator("[data-slot=diff-review-file-header]")).toContainText(["new.txt"]);
  await expect(review).toBeDisabled();
  await expect(diff.getByRole("button", { name: "Eval Builder" })).toBeDisabled();
  await checkout.selectOption(original);
  await expect(review).toBeEnabled();
  shared.model.replies.push({ text: "Reviewed the current orchard." });
  await review.click();
  await expect(replies(page).last()).toContainText("Reviewed the current orchard.");
  await expect(prompts(page).last()).toContainText("/code-review");
  await expect(input(page)).toHaveValue("Pending local note.");
  expect(JSON.stringify(shared.model.requests.at(-1)!.messages.at(-1))).toContain(
    "Review a change for the defects it introduces.",
  );
  expect(shared.model.requests).toHaveLength(2);
});

test("A busy server refuses the toolbar command once without losing the draft", async ({ shared }) => {
  changes(shared);
  const source = await openSource(shared);
  const { page, server } = source;
  const release = shared.model.pause({ text: "The ongoing request." });
  try {
    await submit(page, "Do the current task.");
    await expect(replies(page).last()).toContainText("The ongoing request.");
    await input(page).fill("Leave this for later.");
    const { diff, run } = await reviewActions(source);
    await run(true);
    await expect(diff.getByTestId("review-action-error")).toContainText(/busy|current turn|running/i);
    await expect(input(page)).toHaveValue("Leave this for later.");
    await diff.getByRole("button", { name: "Dismiss" }).click();
    await expect(diff.getByTestId("review-action-error")).toHaveCount(0);
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  expect(shared.model.requests).toHaveLength(2);
  await expect(prompts(page)).toHaveCount(2);
});

test("/eval-builder in the Diff toolbar sends each expanded instruction to the active CLI", async ({ shared }) => {
  changes(shared);
  const source = await openSource(shared);
  const { page, server, id } = source;
  const { model } = shared;
  await input(page).fill("Leave my unpublished notes in the editor.");
  const { diff, run } = await reviewActions(source);
  for (const [index, reviewer] of [false, true].entries()) {
    const response = reviewer
      ? "Ready to evaluate approved tool calls."
      : "Recall  1 of 2 findings caught. Missed duplicate pear entries.";
    model.replies.push({ text: response });
    await run(reviewer);
    await expect
      .poll(async () => ({
        error: await diff.getByTestId("review-action-error").allTextContents(),
        sent: model.requests.length,
      }))
      .toEqual({ error: [], sent: index + 2 });
    await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(index + 2);
    const body = JSON.stringify(model.requests[index + 1]!.messages.at(-1));
    if (reviewer) {
      expect(body).toContain("agent eval-reviewer");
      expect(body).not.toContain("<code_review_prompt>");
    } else {
      expect(body).toContain("Tune `REVIEW.md`");
      expect(body).toContain("more than half of its case's reviews found it");
      expect(body).toContain("each missed bug with what the reviews said instead");
      expect(body).toContain("Holdout cases get the two totals alone");
      expect(body).toContain("Noise:");
      expect(body).toContain("<code_review_prompt>");
      expect(body).toContain("Target: <range>");
    }
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    await expect(replies(page).last()).toContainText(response);
    await expect(prompts(page).last()).toContainText(reviewer ? "/eval-builder reviewer" : "/eval-builder");
    await expect(input(page)).toHaveValue("Leave my unpublished notes in the editor.");
  }
  expect(model.requests).toHaveLength(3);
  expect(model.received("Leave my unpublished notes")).toBe(false);
});

test("/code-review and both evaluation commands load the user's own templates after a live turn", async ({
  shared,
}) => {
  const { home, model } = shared;
  changes(shared);
  const folder = join(home, ".agents", "prompts");
  mkdirSync(folder, { recursive: true });
  for (const [name, text] of [
    ["code-review", "Orchard review for $ARGUMENTS"],
    ["eval-builder", "Compare prior orchard runs for $ARGUMENTS"],
    ["eval-reviewer", "Check earlier permissions for $ARGUMENTS"],
  ] as const)
    writeFileSync(join(folder, name + ".md"), text + "\n");
  const { page, server } = await openSource(shared);
  for (const [command, target] of [
    ["/code-review stable..main", "Orchard review for stable..main"],
    ["/eval-builder pears", "Compare prior orchard runs for pears"],
    ["/eval-builder reviewer plums", "Check earlier permissions for plums"],
  ] as const) {
    const before = model.requests.length;
    const release = model.pause({ text: "Preparing " + before + "." });
    model.replies.push({ text: "Finished " + before + "." });
    try {
      await submit(page, "Prepare review " + before + ".");
      await expect(replies(page).last()).toContainText("Preparing " + before + ".");
      await submit(page, command + " ");
      await expect(input(page)).toHaveValue("");
      expect(model.requests).toHaveLength(before + 1);
    } finally {
      release();
    }
    await expect(replies(page).last()).toContainText("Finished " + before + ".");
    await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(before + 2);
    expect(model.requests).toHaveLength(before + 2);
    const body = JSON.stringify(model.requests.at(-1)!.messages.at(-1));
    expect(body).toContain(target);
    if (command === "/eval-builder pears") expect(body).toContain("Orchard review for <range>");
    expect(body).not.toContain("Review a change for the defects");
    expect(body).not.toContain("Build and run an eval of");
    await expect(prompts(page).last()).toContainText(command);
    await expect(prompts(page).last()).not.toContainText(target);
  }
});

test("/code-review sends the requested target and sees real review rules, Git output and ref errors", async ({
  shared,
}) => {
  const git = changes(shared);
  const { page, server } = await openSource(shared);
  const { model, cwd } = shared;
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  const diff = git("diff", "HEAD", "--", "harvest.txt");
  const results = [
    ["", "git diff HEAD -- harvest.txt", "+Pear"],
    ["stable", "git diff stable...HEAD -- harvest.txt", "+Plum"],
    ["stable..main", "git diff stable main -- harvest.txt", "+Plum"],
    ["bogus-ref", "git diff bogus-ref...HEAD -- harvest.txt", "bogus-ref"],
    // Verify PR selection in the generated instructions. No network request is made.
    ["317", "", ""],
  ] as const;
  let turn = 1;
  for (const [target, command, expected] of results) {
    const before = model.requests.length;
    const action = "/code-review" + (target ? " " + target : "");
    const response = "Review of " + (target || "working tree") + " completed.";
    if (!target) model.replies.push({ tool: { id: "read-rules", name: "Read", input: { file_path: "REVIEW.md" } } });
    if (command) model.replies.push({ tool: { id: "inspect-" + turn, name: "Bash", input: { command } } });
    model.replies.push({ text: response });
    await submit(page, action + " ");
    const result = replies(page).filter({ hasText: response });
    await expect(result.or(allow)).toBeVisible();
    if (await allow.isVisible()) {
      await expect(chat(page)).toContainText(command);
      await allow.click();
    }
    await expect(result).toBeVisible();
    turn++;
    await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(turn);
    const prompt = JSON.stringify(model.requests[before]!.messages.at(-1));
    expect(prompt).toContain("Review a change for the defects it introduces.");
    expect(prompt).toContain("Target: " + target);
    expect(prompt).toContain("REVIEW.md");
    if (!command) expect(prompt).toContain("pull request");
    else {
      const output = JSON.stringify(model.requests.at(-1)!.messages.at(-1));
      expect(output).toContain(expected);
      if (target === "bogus-ref")
        expect(model.requests.at(-1)!.messages.at(-1)?.content).toContainEqual(
          expect.objectContaining({ type: "tool_result", is_error: true }),
        );
    }
    if (!target)
      expect(JSON.stringify(model.requests[before + 1]!.messages.at(-1))).toContain(
        "Check for duplicate pear entries.",
      );
    expect(git("diff", "HEAD", "--", "harvest.txt")).toBe(diff);
    expect(readFileSync(join(cwd, "REVIEW.md"), "utf8")).toBe("Check for duplicate pear entries.\n");
  }
});
