import { describe, expect, test } from "vitest";
import { sendFollowUp } from "./composer-send";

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
