import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { workspaceViewport } from "./app";
import { capture, chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

const firstPrompt = "Sort the Bartlett pear harvest by size.";
const secondPrompt = "Inspect the sorted fruit for damage.";
const script = `export const meta = { name: 'pear-harvest', description: 'Count and inspect pears.', phases: ['Sort', 'Inspect'] }
phase('Sort')
await agent('${firstPrompt}', {label: 'Sort pears'})
phase('Inspect')
return await agent('${secondPrompt}', {label: 'Inspect pears'})`;

const calls = (shared: Shared, prompt: string) =>
  shared.model.requests.filter((request) => JSON.stringify(request.messages[0]?.content).includes(prompt)).length;

function gate() {
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  return { wait, release };
}

async function begin(page: Page, shared: Shared, resumeFromRunId?: string) {
  const label = resumeFromRunId ? "Reusing prior results." : "Started the harvest.";
  shared.model.replies.push(
    {
      tool: {
        id: resumeFromRunId ? "continue-workflow" : "harvest-workflow",
        name: "Workflow",
        input: { script, resumeFromRunId },
      },
    },
    { text: label },
    { text: resumeFromRunId ? "Finished the harvest." : "The first run ended." },
  );
  await submit(
    page,
    resumeFromRunId ? "Resume the pear workflow." : "Use a workflow to count and inspect the harvest.",
  );
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(allow).toBeVisible();
  await allow.click();
  await expect(replies(page)).toContainText([label]);
}

test("/workflows shows phase progress, pauses with P, stops with X and resumes using only unfinished work", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const panel = dialog(page, "/workflows");
  await submit(page, "/workflows ");
  await expect(panel).toContainText("No workflows yet.");
  await panel.getByRole("button", { name: "Done", exact: true }).click();
  const first = gate();
  const second = gate();
  shared.model.scriptChild(firstPrompt, { text: "Sorted pears.", wait: first.wait });
  shared.model.scriptChild(
    secondPrompt,
    { text: "Inspected the first batch.", wait: second.wait },
    { text: "Inspected the final batch." },
  );
  try {
    await begin(page, shared);
    await expect.poll(() => calls(shared, firstPrompt)).toBe(1);
    await submit(page, "/workflows ");
    const run = panel.getByRole("region", { name: "pear-harvest wf-1", exact: true });
    await expect(run).toBeVisible();
    await expect(run).toContainText("Count and inspect pears.");
    await expect(run.getByRole("heading", { name: "Sort", exact: true })).toBeVisible();
    await expect(run.getByRole("heading", { name: "Inspect", exact: true })).toBeVisible();
    await expect(run).toContainText("Sort pears");
    const pause = run.getByRole("button", { name: "Pause", exact: true });
    await pause.focus();
    for (const extra of [{ isComposing: true }, { repeat: true }]) {
      await pause.dispatchEvent("keydown", { key: "p", code: "KeyP", ...extra });
      await expect(pause).toBeEnabled();
    }
    await page.keyboard.press("p");
    const resume = run.getByRole("button", { name: "Resume", exact: true });
    await expect(resume).toBeEnabled();
    first.release();
    await expect(run).toContainText("queued");
    expect(calls(shared, secondPrompt)).toBe(0);
    await capture(page, "workflow-paused");
    await resume.press("p");
    await expect.poll(() => calls(shared, secondPrompt)).toBe(1);
    await expect(run).toContainText("running · 1/2 agents");
    await expect(run.getByRole("button", { name: "Stop agent Inspect pears" })).toBeVisible();
    await run.getByRole("button", { name: "Stop workflow", exact: true }).press("x");
    await expect(run).toContainText("stopped");
    const token = run.locator("code");
    await expect(token).toHaveText(/^[a-zA-Z0-9_-]+$/);
    const resumeFromRunId = await token.innerText();
    await expect(run).toContainText("resumeFromRunId");
    await expect(run.getByRole("button", { name: /^Stop / })).toHaveCount(0);
    second.release();
    await panel.getByRole("button", { name: "Done", exact: true }).click();
    await expect(replies(page)).toContainText(["The first run ended."]);
    await begin(page, shared, resumeFromRunId);
    await expect(replies(page)).toContainText(["Finished the harvest."]);
    await submit(page, "/workflows ");
    const resumed = panel.getByRole("region", { name: "pear-harvest wf-2", exact: true });
    await expect(resumed).toContainText("done · 2/2 agents");
    await expect(resumed).toContainText("cached");
    expect(calls(shared, firstPrompt)).toBe(1);
    expect(calls(shared, secondPrompt)).toBe(2);
    await capture(page, "workflow-resumed");
    await page.keyboard.press("Escape");
    await expect(input(page)).toBeFocused();
  } finally {
    first.release();
    second.release();
  }
});

test("/workflows saves a project and personal command with S and isolates stop-agent from stop-run", async ({
  shared,
}) => {
  const { page } = await openSource(shared, { trustProject: true });
  const first = gate();
  const second = gate();
  shared.model.scriptChild(firstPrompt, { text: "Omit the first step.", wait: first.wait });
  shared.model.scriptChild(secondPrompt, { text: "Inspection finished.", wait: second.wait });
  try {
    await begin(page, shared);
    await expect.poll(() => calls(shared, firstPrompt)).toBe(1);
    await workspaceViewport(page, 720);
    await submit(page, "/workflows ");
    const panel = dialog(page, "/workflows");
    const run = panel.getByRole("region", { name: "pear-harvest wf-1", exact: true });
    await expect(run).toBeVisible();
    const project = join(shared.cwd, ".agents", "workflows", "pear-harvest.js");
    const personal = join(shared.home, ".agents", "workflows", "pear-harvest.js");
    const save = run.getByRole("button", { name: "Save workflow", exact: true });
    await save.press("s");
    const destinations = run.getByRole("group", { name: "Save workflow as /pear-harvest" });
    await expect(destinations).toBeVisible();
    expect(existsSync(project)).toBe(false);
    expect(existsSync(personal)).toBe(false);
    await capture(page, "workflow-save");
    const analysis = await new AxeBuilder({ page }).include('[role="dialog"]').setLegacyMode().analyze();
    expect(analysis.violations.map((item) => item.id)).toEqual([]);
    await destinations.getByRole("button", { name: "Project", exact: true }).click();
    await expect(panel).toContainText("Saved " + project + ".");
    expect(readFileSync(project, "utf8")).toBe(script);
    expect(existsSync(personal)).toBe(false);
    await save.press("s");
    await destinations.getByRole("button", { name: "Personal", exact: true }).click();
    await expect(panel).toContainText("Saved " + personal + ".");
    expect(readFileSync(personal, "utf8")).toBe(script);
    await run.getByRole("button", { name: "View agent Sort pears", exact: true }).click();
    await expect(panel).toContainText(firstPrompt);
    await panel.getByRole("button", { name: "Back to workflow", exact: true }).click();
    await run.getByRole("button", { name: "Stop agent Sort pears", exact: true }).press("x");
    await expect.poll(() => calls(shared, secondPrompt)).toBe(1);
    await expect(run.getByRole("button", { name: "Stop agent Sort pears", exact: true })).toHaveCount(0);
    await expect(run.getByRole("button", { name: "Stop agent Inspect pears", exact: true })).toBeEnabled();
    first.release();
    second.release();
    await expect(run).toContainText("done ·");
    await panel.getByRole("button", { name: "Done", exact: true }).click();
    await input(page).fill("/pear-harvest");
    await expect(page.getByRole("listbox", { name: "Commands" }).getByRole("option", { selected: true })).toContainText(
      "/pear-harvest",
    );
    expect(shared.model.received("Save workflow as /pear-harvest")).toBe(false);
  } finally {
    first.release();
    second.release();
  }
});
