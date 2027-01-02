import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { isBusyRefusal, sendFollowUp, steeredAgent } from "./composer-send";

describe("sendFollowUp", () => {
  const send = async (...refusals: string[]) => {
    const calls: string[] = [];
    await sendFollowUp("steer", {
      server: async (action) => {
        calls.push(action);
        const reason = refusals.shift();
        if (reason) throw new Error(reason);
      },
      wait: () => calls.push("wait"),
      taken: () => calls.push("taken"),
    });
    return calls;
  };

  test("only a message the server took moves on to another session", async () => {
    expect(await send()).toEqual(["steer", "taken"]);
    expect(await send("A message is already waiting. Queue this one to keep them in order.")).toEqual([
      "steer",
      "queue",
      "taken",
    ]);
    expect(await send("The turn already ended. Send the message as a new prompt.")).toEqual(["steer", "wait"]);
    await expect(send("The connection closed.")).rejects.toThrow("The connection closed.");
  });
});

test("a refusal of a busy thread is known by the words the CLI refuses with", () => {
  const busy = "The session is busy. Wait for the turn to finish, steer it or queue your message.";
  expect(readFileSync(join(import.meta.dirname, "../../../cli/src/tui/controls.rs"), "utf8")).toContain(`"${busy}"`);
  expect([new Error(busy), busy, new Error("The connection closed.")].map(isBusyRefusal)).toEqual([true, true, false]);
});

test("names the agent a message steers, and none that cannot be steered", () => {
  const names = [
    ["copilot", "--headless", "--stdio"],
    ["ade-grok", "acp"],
    ["opencode", "acp"],
    ["kiro-cli", "acp"],
    ["npx", "-y", "/opt/bin/claude-agent-acp"],
    ["codex", "app-server"],
  ].map(steeredAgent);
  expect(names).toEqual(["Copilot", "Grok", "OpenCode", "Kiro", "Claude", null]);
});
