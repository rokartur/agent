import { invoke } from "@tauri-apps/api/core";
import { beforeEach, expect, test, vi } from "vitest";
import { commandMenu } from "./composer-menu-items";
import { chipsOf, withoutChip } from "./composer-mentions";
import { promptParts, savedSecrets } from "./composer-tokens";
import { savedKey } from "./pasted-keys";
import { promptMarkdown, promptMention } from "./prompt-markdown";
import { nameProblem, pastedSecret } from "./secret-name";
import { addedSecret, forgetSecret, namesForgottenSecret, sendSecrets, sentSecrets } from "./unsent-secrets";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve()) }));
beforeEach(() => vi.mocked(invoke).mockClear());

const file = (digit: string) => "/Users/ann/.agents/secrets/files/" + digit.repeat(32);
const token = "ghp_" + "aB3dE6gHJ9k2".repeat(3);

test("a secret in the message is a chip with its name, which takes the whole reference with it", () => {
  const [one, two] = [savedKey("API_KEY", file("a")), savedKey("DB_PASS", file("b"))];
  const text = `Use ${one} and ${two} with @src/main.rs`;
  const chips = chipsOf(promptParts(text));
  expect(chips.map(({ kind, label }) => [kind, label])).toEqual([
    ["secret", "API_KEY"],
    ["secret", "DB_PASS"],
    ["file", "main.rs"],
  ]);
  expect(withoutChip(text, chips[0]!)).toBe(`Use and ${two} with @src/main.rs`);
  expect(
    promptParts(text)
      .map((part) => part.text)
      .join(""),
  ).toBe(text);
  expect(savedSecrets("```\n" + one + "\n```")).toEqual([]);
  const windows = savedKey("KEY", "C:\\Users\\Ann\\.agents\\secrets\\files\\" + "c".repeat(32));
  expect(savedSecrets(windows).map((secret) => secret.name)).toEqual(["KEY"]);
  const href = /\((ade-mention:[^)]+)\)/.exec(promptMarkdown(one))![1]!;
  expect(promptMention(href)).toEqual({ kind: "secret", label: "API_KEY", value: file("a") });
});

test("a name is a variable's, is free, and is never the secret itself", () => {
  expect(nameProblem("API_KEY", "x", ["DB_PASS"])).toBeNull();
  expect(nameProblem("API_KEY", "x", ["API_KEY"])).toBe("taken");
  for (const name of ["", "1KEY", "API KEY", "API-KEY", "K".repeat(65)])
    expect(nameProblem(name, "", [])).toBe("invalid");
  for (const name of [token, "sk-" + "a1".repeat(20), "wJalrXUtnFEMIK7MDENGbPxRfiCY"])
    expect(nameProblem(name, "", [])).toBe("secret");
  expect(nameProblem("hunter2", "hunter2", [])).toBe("secret");
});

test("a pasted assignment fills both fields and a bare value only its own", () => {
  expect(pastedSecret("export DB_PASS='hunter2'")).toEqual({ name: "DB_PASS", value: "hunter2" });
  expect(pastedSecret(token)).toEqual({ name: "GITHUB_TOKEN", value: token });
  for (const text of ["hunter2", "ABCD==", "a=b"]) expect(pastedSecret(text)).toBeNull();
});

test("/secret is offered anywhere in the prompt and only where a secret can be added", () => {
  const commands = [{ name: "compact", description: "", hint: "" }];
  const labels = (query: string, atStart: boolean, secrets: boolean) =>
    commandMenu({ commands, query, atStart, secrets }).map((item) => item.label);
  expect(labels("", true, true)).toEqual(["/compact", "/secret"]);
  expect(labels("sec", false, true)).toEqual(["/secret"]);
  expect(labels("secret", true, false)).toEqual([]);
});

test("a secret taken out before sending is deleted, and one that went is left to its agent", async () => {
  addedSecret(file("d"));
  addedSecret(file("e"));
  sentSecrets(`Deploy with ${savedKey("SENT", file("e"))}`);
  await forgetSecret(file("e"));
  expect(invoke).not.toHaveBeenCalled();
  await forgetSecret(file("d"));
  expect(vi.mocked(invoke).mock.calls).toEqual([["forget_message_secret", { path: file("d") }]]);
  expect(namesForgottenSecret(savedKey("GONE", file("d")))).toBe(true);
  expect(namesForgottenSecret(savedKey("SENT", file("e")))).toBe(false);
});

test("a secret of a refused message can still be taken out, and one on its way is left to its agent", async () => {
  addedSecret(file("f"));
  const text = `Deploy with ${savedKey("KEY", file("f"))}`;
  await sendSecrets(text, () => forgetSecret(file("f")));
  expect(invoke).not.toHaveBeenCalled();
  addedSecret(file("f"));
  await expect(sendSecrets(text, () => Promise.reject(new Error("A turn is running.")))).rejects.toThrow("turn");
  await forgetSecret(file("f"));
  expect(vi.mocked(invoke).mock.calls).toEqual([["forget_message_secret", { path: file("f") }]]);
});
