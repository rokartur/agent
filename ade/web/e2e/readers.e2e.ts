// Throwaway: drives the packaged app beside a running screen reader.
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { Page } from "@playwright/test";
import { invoke, newHome, seedIndex, test as plain } from "./app";
import { chat, input, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

const out = process.env.ADE_READER_OUT!;
const scripts = join(process.cwd(), "..", "scripts", "a11y");
const run = (file: string, args: string[]) => {
  try {
    return execFileSync(file, args, { encoding: "utf8", timeout: 60_000 }).trim();
  } catch (error) {
    return "! " + String(error).slice(0, 400);
  }
};
const powershell = (script: string, ...args: string[]) =>
  run("powershell.exe", ["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", join(scripts, script), ...args]);
function note(text: string) {
  const line = `${new Date().toISOString().slice(11, 23)} ${text}`;
  console.log(line);
  appendFileSync(join(out, "marks.log"), line + "\n");
}
let shots = 0;
function shot() {
  const file = join(out, `shot-${process.pid}-${String(++shots).padStart(2, "0")}.png`);
  if (process.platform === "darwin") run("screencapture", ["-x", file]);
  else if (process.platform === "linux") run("import", ["-window", "root", file]);
  else powershell("shot.ps1", file);
}
async function front(page: Page, pid: number) {
  if (process.platform === "darwin")
    note(
      "front " +
        run("osascript", [
          "-e",
          `tell application "System Events" to set frontmost of (first process whose unix id is ${pid}) to true`,
        ]),
    );
  else if (process.platform === "linux")
    note(
      "front " +
        run("sh", ["-c", `xdotool search --onlyvisible --pid ${pid} | tail -1 | xargs xdotool windowactivate --sync`]),
    );
  else note("front " + powershell("front.ps1", String(pid)));
  await page.bringToFront();
  await delay(4_000);
}
async function heard(label: string, wait = 6_000) {
  await delay(wait);
  if (process.env.ADE_READER_ASK) note(`asked after ${label}: ` + powershell("narrator.ps1"));
  shot();
}

test("shown session", async ({ shared }) => {
  test.setTimeout(300_000);
  if (process.env.DBUS_SESSION_BUS_ADDRESS) shared.env.DBUS_SESSION_BUS_ADDRESS = process.env.DBUS_SESSION_BUS_ADDRESS;
  const app = await shared.open();
  const { page } = app;
  await chat(page).getByRole("button", { name: "Add project" }).click();
  const project = page.getByRole("dialog", { name: "Add project" });
  await project.getByRole("option", { name: /^Local folder\b/ }).click();
  const path = project.getByRole("combobox", { name: /^Enter path/ });
  await path.fill(shared.cwd);
  await expect(project.getByRole("button", { name: /^Add \(/ })).toBeEnabled();
  await path.press("Enter");
  await expect(project).toHaveCount(0);
  await expect(input(page)).toBeVisible();
  await front(page, app.process.pid!);
  note("CONTROL focus on the button New terminal");
  await page.getByRole("button", { name: "New terminal", exact: true }).focus();
  await heard("control");
  const status = chat(page).getByRole("status").first();
  const append = { id: "append", name: "Bash", input: { command: "echo approved >> receipt.txt" } };
  const release = shared.model.pause({ text: "Starting", tool: append });
  shared.model.replies.push({ text: "Saved receipt" });
  await input(page).focus();
  await delay(3_000);
  note("CASE working: prompt sent");
  await submit(page, "Write a receipt");
  await expect(status).toHaveText("Agent working");
  note("region: " + (await status.textContent()));
  await heard("working");
  note("CASE approval: the tool asks");
  release();
  await expect(status).toHaveText("Needs approval");
  note("region: " + (await status.textContent()));
  await heard("approval");
  note("CASE done: Allow once pressed");
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  await expect(status).toHaveText("Agent done");
  note("region: " + (await status.textContent()));
  await heard("done");
  shared.model.replies.push({ error: "Fixture provider error 218." });
  await input(page).focus();
  await delay(3_000);
  note("CASE failed: prompt sent, the provider refuses");
  await submit(page, "Check errors.");
  await expect(status).toHaveText("Agent failed");
  note("region: " + (await status.textContent()));
  await heard("failed");
  note("END shown session");
});

plain("background session", async ({ launch }) => {
  plain.setTimeout(300_000);
  const home = newHome();
  mkdirSync(join(home, "project"));
  const row = (id: string, title: string, updated: number) => ({
    id,
    title,
    cwd: join(home, "project"),
    updated,
    command: [process.env.ADE_APP!, "--fake-agent"],
  });
  seedIndex(home, [row("orchard", "Orchard report", 1), row("garden", "Garden notes", 2)]);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1" });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "garden");
  await front(page, app.process.pid!);
  note("CONTROL focus on the button New terminal");
  await page.getByRole("button", { name: "New terminal", exact: true }).focus();
  await heard("control");
  await input(page).focus();
  await delay(3_000);
  const status = page.getByTestId("chat").getByRole("status").first();
  note("CASE shown since the start: a turn starts in Garden notes");
  await submit(page, "Check this");
  await expect(status).toHaveText("Agent working");
  await expect(status).toHaveText("Agent done", { timeout: 20_000 });
  note("region: " + (await status.textContent()));
  await heard("shown since the start");
  const region = page.locator("[data-background-announcement]");
  for (const turn of [1, 2]) {
    // Both turns end with the same words, so the reader says something else between them.
    await page.getByRole("button", { name: "New terminal", exact: true }).focus();
    await delay(4_000);
    await input(page).focus();
    await delay(3_000);
    note(`CASE background ${turn}: a turn starts in Orchard report`);
    await invoke(page, "send_prompt", { id: "orchard", text: "Check this", attachments: [] });
    // The second turn ends with the same words, so wait for the turn and not only for the text.
    await delay(turn === 1 ? 0 : 5_000);
    await expect(region).toHaveText("Orchard report: Finished", { timeout: 20_000 });
    note("region: " + (await region.textContent()));
    await heard("background " + turn);
  }
  note("END background session");
});

// Which way of writing the same words twice does each reader say twice? Regions put into the app's own page.
plain("probe", async ({ launch }) => {
  plain.setTimeout(600_000);
  const home = newHome();
  mkdirSync(join(home, "project"));
  seedIndex(home, [
    {
      id: "garden",
      title: "Garden notes",
      cwd: join(home, "project"),
      updated: 2,
      command: [process.env.ADE_APP!, "--fake-agent"],
    },
  ]);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "garden");
  await front(page, app.process.pid!);
  const terminal = page.getByRole("button", { name: "New terminal", exact: true });
  await page.evaluate(() => {
    for (const name of ["old", "swap", "gap", "expire", "additions", "pair-0", "pair-1"]) {
      const region = document.createElement(name === "old" ? "p" : "div");
      region.id = "probe-" + name;
      region.className = "sr-only";
      region.ariaLive = "polite";
      if (name === "old") region.ariaAtomic = "true";
      if (name === "additions") region.setAttribute("aria-relevant", "additions");
      document.querySelector("main")!.prepend(region);
    }
  });
  await delay(3_000);
  for (const [variant, words] of [
    ["old", "Alpha done"],
    ["swap", "Bravo done"],
    ["gap", "Charlie done"],
    ["expire", "Delta done"],
    ["additions", "Echo done"],
    ["pair", "Foxtrot done"],
  ] as const)
    for (const turn of [1, 2, 3]) {
      await terminal.focus();
      await delay(3_500);
      await input(page).focus();
      await delay(3_500);
      note(`PROBE ${variant} ${turn}: ${words}`);
      await page.evaluate(
        async ([variant, words, turn]) => {
          const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
          const region = document.getElementById("probe-" + (variant === "pair" ? `pair-${turn % 2}` : variant))!;
          const child = document.createElement("p");
          child.textContent = words;
          if (variant === "old") {
            region.textContent = "";
            await wait(50);
            region.textContent = words;
          } else if (variant === "swap") region.replaceChildren(child);
          else if (variant === "gap") {
            region.replaceChildren();
            await wait(500);
            region.replaceChildren(child);
          } else if (variant === "pair") {
            document.getElementById(`probe-pair-${1 - (turn % 2)}`)!.replaceChildren();
            region.replaceChildren(child);
          } else {
            region.append(child);
            setTimeout(() => child.remove(), 1_000);
          }
        },
        [variant, words, turn] as const,
      );
      await heard(`${variant} ${turn}`, 3_500);
    }
  note("END probe");
});
