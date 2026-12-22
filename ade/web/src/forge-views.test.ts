import { describe, expect, it } from "vitest";
import { gitSummary } from "./forge-git-actions";
import type { ForgeGitStatus, ForgeHostStatus, ForgeLink, ForgeSettings } from "./forge-ipc";
import { linkFacts } from "./forge-links";
import { hostSetting, hostSummary, linesMap, mapLines, withHost } from "./forge-settings";
import { adfText, trackerIssue } from "./forge-tracker";

const status = (part: Partial<ForgeGitStatus> = {}): ForgeGitStatus => ({
  repo: true,
  branch: "feature",
  detached: false,
  head: "0123456789abcdef",
  default_branch: "main",
  on_default: false,
  remote: "git@github.com:acme/api.git",
  provider: "github",
  upstream: "origin/feature",
  ahead: 0,
  behind: 0,
  files: [],
  template: false,
  pushing: false,
  warning: "",
  ...part,
});

const settings = (part: Partial<ForgeSettings> = {}): ForgeSettings => ({
  hosts: [],
  offered: [],
  owner_accounts: {},
  repo_accounts: {},
  writing_style: "repo_conventions",
  writing_instructions: "",
  follow_templates: true,
  writer_model: "",
  auto_pull: false,
  auto_pull_projects: {},
  merge_method: "",
  merge_methods: {},
  remove_agent_credits: false,
  pr_links_open_in_app: true,
  review_guides: false,
  review_guide_model: "",
  review_guide_instructions: "",
  git_actions_shown: true,
  views: [],
  linear: [],
  jira: [],
  ...part,
});

describe("the Git actions summary", () => {
  it("names the branch, its distance from upstream and what changed", () => {
    expect(gitSummary(status())).toBe("feature");
    expect(gitSummary(status({ ahead: 2, behind: 1, files: [{ path: "a", status: "M" }] }))).toBe(
      "feature · 2 ahead · 1 behind · 1 changed file",
    );
    expect(gitSummary(status({ upstream: "" }))).toBe("feature · not pushed yet");
    expect(gitSummary(status({ remote: "", upstream: "" }))).toBe("feature · no remote");
  });
  it("says so for a detached HEAD and for a folder outside Git", () => {
    expect(gitSummary(status({ detached: true, branch: "" }))).toBe("Detached at 0123456");
    expect(gitSummary(status({ repo: false }))).toBe("This folder is not a Git repository.");
  });
});

describe("a linked item's row", () => {
  const link: ForgeLink = {
    kind: "pr",
    number: 7,
    title: "Add API",
    state: "OPEN",
    url: "",
    checks: "1 failed",
    watching: true,
    error: "",
    provider: "github",
    assignees: [],
    comments: 0,
    pull: null,
  };
  it("shows the state, the checks and the watch", () => {
    expect(linkFacts(link)).toBe("Open · 1 failed · Watching");
    expect(linkFacts({ ...link, state: "MERGED", checks: "", watching: false })).toBe("Merged");
  });
  it("is empty for a link whose status could not be read", () => {
    expect(linkFacts({ ...link, state: "", checks: "", watching: false })).toBe("");
  });
});

describe("host settings", () => {
  const host: ForgeHostStatus = {
    provider: "github",
    label: "GitHub",
    cli: "gh",
    installed: true,
    version: "gh version 2.81.0",
    accounts: [
      { host: "github.com", login: "me", active: true, error: "" },
      { host: "github.com", login: "work", active: false, error: "" },
      { host: "github.com", login: "old", active: false, error: "token expired" },
    ],
    auth: "cli",
    hint: "",
    link: "",
    can: [],
  };
  it("summarises the tool and the sign-in without the broken logins", () => {
    expect(hostSummary(host)).toBe("gh version 2.81.0 · me (active), work");
    expect(hostSummary({ ...host, auth: "saved" })).toBe("gh version 2.81.0 · saved token");
    expect(hostSummary({ ...host, installed: false, version: "", accounts: [], auth: "none" })).toBe(
      "gh is not installed · not signed in",
    );
    expect(hostSummary({ ...host, cli: "", installed: false, version: "", auth: "none" })).toBe("not signed in");
  });
  it("keeps a known host's setting only while it says something", () => {
    const blank = hostSetting(settings(), "github.com", "github");
    const chosen = withHost(settings(), { ...blank, account: "work" }, true);
    expect(chosen.hosts).toEqual([{ ...blank, account: "work" }]);
    expect(withHost(chosen, blank, true).hosts).toEqual([]);
    expect(hostSetting(chosen, "GitHub.com", "github").account).toBe("work");
  });
  it("keeps a self-hosted host even with nothing set, since the entry is what names its kind", () => {
    const own = hostSetting(settings(), "git.acme.dev", "gitlab");
    expect(withHost(settings(), own, false).hosts).toEqual([own]);
  });
  it("reads account maps from key = value lines and skips what is not one", () => {
    const map = linesMap("GitHub.com/Acme = work\n\nnot a pair\n = x\ngithub.com/me/api=me");
    expect(map).toEqual({ "github.com/acme": "work", "github.com/me/api": "me" });
    expect(linesMap(mapLines(map))).toEqual(map);
  });
});

describe("tracker issues", () => {
  it("reads a Linear issue", () => {
    const issue = trackerIssue(
      { type: "linear", account: "acme" },
      {
        identifier: "ENG-1",
        title: "Crash",
        description: "It crashes.",
        url: "https://linear.app/acme/issue/ENG-1",
        state: { name: "Todo" },
        assignee: null,
        labels: { nodes: [{ name: "bug" }] },
        comments: { nodes: [{ body: "Seen it.", user: { name: "Ann" } }] },
      },
    );
    expect(issue).toEqual({
      id: "ENG-1",
      title: "Crash",
      state: "Todo",
      assignee: "",
      labels: ["bug"],
      url: "https://linear.app/acme/issue/ENG-1",
      body: "It crashes.",
      comments: [{ author: "Ann", body: "Seen it." }],
    });
  });
  it("reads a Jira issue, its document text and its browse link", () => {
    const doc = (...paragraphs: string[]) => ({
      type: "doc",
      content: paragraphs.map((text) => ({ type: "paragraph", content: [{ type: "text", text }] })),
    });
    const issue = trackerIssue(
      { type: "jira", site: "acme.atlassian.net" },
      {
        key: "SUP-3",
        fields: {
          summary: "Refund",
          description: doc("First.", "Second."),
          status: { name: "Waiting for support" },
          assignee: { displayName: "Bo" },
          labels: ["billing"],
          comment: { comments: [{ author: { displayName: "Ann" }, body: doc("On it.") }] },
        },
      },
    );
    expect(issue.body).toBe("First.\n\nSecond.");
    expect(issue.url).toBe("https://acme.atlassian.net/browse/SUP-3");
    expect(issue.comments).toEqual([{ author: "Ann", body: "On it." }]);
    expect(issue.state).toBe("Waiting for support");
  });
  it("gives empty text for a missing document and for a list with nothing in it", () => {
    expect(adfText(null)).toBe("");
    expect(trackerIssue({ type: "jira", site: "acme.atlassian.net" }, {}).url).toBe("");
    expect(trackerIssue({ type: "linear", account: "acme" }, null).id).toBe("");
  });
});
