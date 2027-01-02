import { describe, expect, it } from "vitest";
import type { ForgeHostStatus, ForgeSettings } from "./forge-ipc";
import { hostSetting, hostState, linesMap, mapLines, reviewModel, withHost, withPart } from "./forge-settings-model";

const settings = { hosts: [] as ForgeSettings["hosts"] } as ForgeSettings;
const status: ForgeHostStatus = {
  provider: "github",
  label: "GitHub",
  cli: "gh",
  installed: true,
  version: "2.81.0",
  accounts: [],
  auth: "none",
  hint: "Run `gh auth login`.",
  link: "",
  can: ["list"],
};
const login = (host: string, name: string, active = false) => ({ ...account, host, login: name, active });
const account = { host: "", login: "", active: false, error: "" };
const github = hostSetting(settings, "github.com", "github");

describe("hostState", () => {
  it("names the active login of the host", () => {
    const state = hostState(
      github,
      { ...status, auth: "cli", accounts: [login("github.com", "work"), login("github.com", "home", true)] },
      true,
    );
    expect(state).toMatchObject({ signedIn: true, line: ["Authenticated as {account}", { account: "home" }] });
  });

  it("does not lend a public host's login to a self-hosted one", () => {
    const own = hostSetting(settings, "git.acme.dev", "github");
    const cli = { ...status, auth: "cli", accounts: [login("github.com", "home", true)] };
    expect(hostState(own, cli, false).signedOut).toBe(true);
    expect(hostState({ ...own, token: "keychain:acme" }, cli, false).signedIn).toBe(true);
  });

  it("tells a missing tool from a missing sign-in", () => {
    expect(hostState(github, status, true)).toMatchObject({ signedOut: true, line: ["Run `gh auth login`."] });
    const missing = hostState(github, { ...status, installed: false }, true);
    expect(missing.signedOut).toBe(false);
    expect(missing.missing).toContain("brew install gh");
  });
});

describe("withHost", () => {
  it("replaces a host by name, whatever its case, and drops a public one that says nothing", () => {
    const first = withHost(settings, { ...github, disabled: true }, true);
    const again = withHost(first, { ...github, host: "GitHub.com", token: "keychain:gh" }, true);
    expect(again.hosts).toHaveLength(1);
    expect(withHost(again, github, true).hosts).toEqual([]);
    expect(withHost(settings, github, false).hosts).toEqual([github]);
  });
});

it("changes an account in the list, or adds the first one", () => {
  const none = { name: "", key: "" };
  expect(withPart([], 0, { key: "keychain:linear" }, none)).toEqual([{ name: "", key: "keychain:linear" }]);
  expect(withPart([none, none], 1, { name: "Acme" }, none)).toEqual([none, { name: "Acme", key: "" }]);
});

it("reads account lines back as they were written", () => {
  const map = { "github.com/acme": "work", "github.com/acme/api": "ci" };
  expect(linesMap(mapLines(map))).toEqual(map);
  expect(linesMap("no separator\n = nobody\ngithub.com/x =")).toEqual({});
});

it("splits the review model from its agent", () => {
  expect(reviewModel("")).toEqual({ agent: "codex", model: "" });
  expect(reviewModel("claude:model:tag")).toEqual({ agent: "claude", model: "model:tag" });
});
