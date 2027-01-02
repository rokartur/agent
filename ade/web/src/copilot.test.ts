import { expect, test } from "vitest";
import { harnessChoices } from "./composer-controls";
import type { AuthFlow } from "./onboarding-ipc";
import { agentSteps, NO_MARKS } from "./onboarding-model";

const stepsOf = (interaction: AuthFlow["interaction"]) =>
  agentSteps({
    phase: "signIn",
    flow: {
      id: "flow",
      provider: "copilot",
      method: "github",
      methods: [],
      phase: "waiting",
      interaction,
      message: "",
    },
    marks: NO_MARKS,
    signsInHere: true,
  }).steps[1];

test("the sign-in shows the code to enter, and asks before the login goes in a plain file", () => {
  expect(
    stepsOf({
      kind: "browser",
      url: "https://acme.ghe.com/login/device",
      host: "acme.ghe.com",
      accepts_code: false,
      user_code: "ABCD-1234",
      opened: false,
    }),
  ).toEqual({ kind: "openPage", host: "acme.ghe.com", code: "ABCD-1234" });
  expect(stepsOf({ kind: "plain_file" })).toEqual({ kind: "plainFile" });
});

test("a Copilot thread from before its own server keeps its command under the same name", () => {
  const agents = [{ name: "GitHub Copilot", command: ["copilot", "--headless", "--no-auto-update", "--stdio"] }];
  expect(harnessChoices(agents, ["copilot", "--acp"])[0]).toEqual({
    name: "GitHub Copilot",
    command: ["copilot", "--acp"],
  });
  expect(harnessChoices(agents, ["qwen", "--acp"])[0]?.name).toBe("qwen");
});
