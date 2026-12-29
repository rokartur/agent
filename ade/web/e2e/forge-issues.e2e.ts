// FORGE-14: the Issues page on each host it reaches, against a fake gh, glab, az or gt that records its calls: browsing,
// filters, a saved view, a new issue, every edit, a comment, a reaction, the state and the link to the session.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { ClientAccessView, PairingTicket_Serialize } from "../src/client-access-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

type Answer = [prefix: string, reply: unknown];
type Item = { number: number; title: string; label: string; assignee: string; closed: boolean };
/** What a step makes the host's tool do: the call, and what is written on its stdin or in its file. */
type Write = { call: RegExp; sent?: unknown };
type Host = {
  name: string;
  tool: "gh" | "glab" | "az" | "gt";
  remote: string;
  page: (number: number) => string;
  template?: string;
  answers: (items: Item[]) => Answer[];
  writes: Record<
    "create" | "rename" | "body" | "assign" | "unassign" | "label" | "comment" | "react" | "close" | "reopen",
    Write
  >;
};

const windows = process.platform === "win32";
const AT = "2026-01-02T00:00:00Z";
const ITEMS: Item[] = [
  { number: 9, title: "Crash on start", label: "bug", assignee: "bob", closed: false },
  { number: 10, title: "Slow list", label: "ui", assignee: "cid", closed: false },
];

const HOSTS: Host[] = [
  {
    name: "GitHub",
    tool: "gh",
    remote: "https://github.com/me/api.git",
    page: (number) => `https://github.com/me/api/issues/${number}`,
    template: ".github/ISSUE_TEMPLATE",
    answers: (items) => {
      const shown = items.map((item) => ({
        ...item,
        url: `https://github.com/me/api/issues/${item.number}`,
        state: item.closed ? "CLOSED" : "OPEN",
        author: { login: "ann" },
        labels: [{ name: item.label }],
        assignees: [{ login: item.assignee }],
        body: "It stops",
        updatedAt: AT,
        comments: [{ id: "IC_1", body: "Same here", author: { login: "eve" } }],
      }));
      return [
        ["issue list", shown],
        ["issue view 9", shown[0]],
        ["api graphql", { data: {} }],
        ["issue create", "https://github.com/me/api/issues/11\n"],
        ...["edit", "comment", "close", "reopen"].map((verb): Answer => [`issue ${verb} 9`, ""]),
      ];
    },
    writes: {
      create: { call: /^issue create --title=\[Bug\] --body=Steps --label=bug$/ },
      rename: { call: /^issue edit 9 --title=Crash at start$/ },
      body: { call: /^issue edit 9 --body=Tap twice$/ },
      assign: { call: /^issue edit 9 --add-assignee=dan$/ },
      unassign: { call: /^issue edit 9 --remove-assignee=bob$/ },
      label: { call: /^issue edit 9 --add-label=ui$/ },
      comment: { call: /^issue comment 9 --body=Seen$/ },
      react: { call: /^api graphql .*addReaction\(input:\{subjectId:\$id,content:HEART\}.*id=IC_1/ },
      close: { call: /^issue close 9$/ },
      reopen: { call: /^issue reopen 9$/ },
    },
  },
  {
    name: "GitLab",
    tool: "glab",
    remote: "https://gitlab.com/group/api.git",
    page: (number) => `https://gitlab.com/group/api/-/issues/${number}`,
    template: ".gitlab/issue_templates",
    answers: (items) => {
      const shown = items.map((item) => ({
        iid: item.number,
        title: item.title,
        description: "It stops",
        state: item.closed ? "closed" : "opened",
        web_url: `https://gitlab.com/group/api/-/issues/${item.number}`,
        author: { username: "ann" },
        labels: [item.label],
        assignees: [{ username: item.assignee }],
        updated_at: AT,
        references: { full: `group/api#${item.number}` },
      }));
      const of = "api projects/:id/issues/9";
      return [
        ["issue list", shown],
        [`${of}/notes/31/award_emoji`, {}],
        [`${of}/notes`, [{ id: 31, body: "Same here", author: { username: "eve" }, created_at: AT }]],
        [of, shown[0]],
        ["api graphql", { data: {} }],
        ["issue create", "https://gitlab.com/group/api/-/issues/11\n"],
        ...["update", "note", "close", "reopen"].map((verb): Answer => [`issue ${verb} 9`, ""]),
      ];
    },
    writes: {
      create: { call: /^issue create --title=\[Bug\] --description=Steps --yes --label=bug$/ },
      rename: { call: /^issue update 9 --title=Crash at start$/ },
      body: { call: /^api projects\/:id\/issues\/9 --method PUT /, sent: { description: "Tap twice" } },
      assign: { call: /^issue update 9 --assignee=\+dan$/ },
      unassign: { call: /^issue update 9 --assignee=-bob$/ },
      label: { call: /^issue update 9 --label=ui$/ },
      comment: { call: /^issue note 9 --message=Seen$/ },
      react: { call: /^api projects\/:id\/issues\/9\/notes\/31\/award_emoji\?name=heart --method POST/ },
      close: { call: /^issue close 9$/ },
      reopen: { call: /^issue reopen 9$/ },
    },
  },
  {
    name: "Azure DevOps",
    tool: "az",
    remote: "https://dev.azure.com/org/project/_git/api",
    page: (number) => `https://dev.azure.com/org/project/_workitems/edit/${number}`,
    answers: (items) => {
      const shown = items.map((item) => ({
        id: item.number,
        rev: 2,
        fields: {
          "System.TeamProject": "project",
          "System.WorkItemType": "Issue",
          "System.State": item.closed ? "Done" : "To Do",
          "System.Title": item.title,
          "System.Description": "It stops",
          "System.Tags": item.label,
          "System.CreatedBy": { uniqueName: "ann" },
          "System.AssignedTo": { uniqueName: item.assignee },
          "System.ChangedDate": AT,
        },
      }));
      const states = [
        { name: "To Do", category: "Proposed" },
        { name: "Doing", category: "InProgress" },
        { name: "Done", category: "Completed" },
      ];
      const said = { id: 31, text: "Same here", createdBy: { uniqueName: "eve" }, createdDate: AT };
      const part = "devops invoke --area wit --resource";
      return [
        [`${part} workitemtypes`, { value: [{ name: "Issue", states }] }],
        [`${part} wiql`, { workItems: items.map(({ number }) => ({ id: number })) }],
        [`${part} workitemsbatch`, { value: shown }],
        [`${part} commentsReactions`, {}],
        [`${part} comments`, { comments: [said] }],
        ["boards work-item show", shown[0]],
        ["boards work-item create", { id: 11 }],
        ["boards work-item update", shown[0]],
      ];
    },
    writes: {
      create: { call: /^boards work-item create --project project --type Issue --title=@-/, sent: "[Bug]" },
      rename: { call: /^boards work-item update --id 9 --title=@-/, sent: "Crash at start" },
      body: { call: /^boards work-item update --id 9 --description=@-/, sent: "Tap twice" },
      assign: { call: /^boards work-item update --id 9 --fields System\.AssignedTo=dan / },
      unassign: { call: /^boards work-item update --id 9 --fields System\.AssignedTo= / },
      label: { call: /^boards work-item update --id 9 --fields System\.Tags=bug; ui / },
      comment: { call: /--resource comments .*workItemId=9 .*--http-method POST/, sent: { text: "Seen" } },
      react: { call: /--resource commentsReactions .*commentId=31 reactionType=heart .*--http-method PUT/ },
      close: { call: /^boards work-item update --id 9 --state Done / },
      reopen: { call: /^boards work-item update --id 9 --state To Do / },
    },
  },
  {
    name: "Forgejo",
    tool: "gt",
    remote: "https://codeberg.org/me/api.git",
    page: (number) => `https://codeberg.org/me/api/issues/${number}`,
    template: ".forgejo/ISSUE_TEMPLATE",
    answers: (items) => {
      const labels = [
        { id: 5, name: "bug" },
        { id: 6, name: "ui" },
      ];
      const shown = items.map((item) => ({
        number: item.number,
        title: item.title,
        body: "It stops",
        state: item.closed ? "closed" : "open",
        user: { login: "ann" },
        labels: labels.filter(({ name }) => name === item.label),
        assignees: [{ login: item.assignee }],
        updated_at: AT,
      }));
      const root = "https://codeberg.org/api/v1/repos/me/api/";
      const at = (method: string, path: string) => `api --host https://codeberg.org --method ${method} ${root}${path}`;
      return [
        [at("GET", "issues/9/comments"), [{ id: 31, body: "Same here", user: { login: "eve" }, created_at: AT }]],
        [at("GET", "issues/9"), shown[0]],
        [at("GET", "labels"), labels],
        [at("GET", "issues"), shown],
        [at("POST", "issues/comments/31/reactions"), {}],
        [at("POST", "issues/9/comments"), {}],
        [at("POST", "issues/9/labels"), []],
        [at("PATCH", "issues/9"), {}],
        [at("POST", "issues"), { number: 11 }],
      ];
    },
    writes: {
      create: { call: /POST \S+\/issues /, sent: { title: "[Bug]", body: "Steps", labels: [5] } },
      rename: { call: /PATCH \S+\/issues\/9 /, sent: { title: "Crash at start" } },
      body: { call: /PATCH \S+\/issues\/9 /, sent: { body: "Tap twice" } },
      assign: { call: /PATCH \S+\/issues\/9 /, sent: { assignees: ["bob", "dan"] } },
      unassign: { call: /PATCH \S+\/issues\/9 /, sent: { assignees: [] } },
      label: { call: /POST \S+\/issues\/9\/labels /, sent: { labels: [6] } },
      comment: { call: /POST \S+\/issues\/9\/comments /, sent: { body: "Seen" } },
      react: { call: /POST \S+\/issues\/comments\/31\/reactions /, sent: { content: "heart" } },
      close: { call: /PATCH \S+\/issues\/9 /, sent: { state: "closed" } },
      reopen: { call: /PATCH \S+\/issues\/9 /, sent: { state: "open" } },
    },
  },
];

let compiled: string | undefined;

/** A home whose folder is a checkout of `host`'s repository, with its tool recorded. */
function checkout(host: Host) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiled) {
    compiled = join(newHome(), windows ? "forge.exe" : "forge");
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiled]);
  }
  copyFileSync(compiled, join(bin, windows ? `${host.tool}.exe` : host.tool));
  if (windows && host.tool === "az") writeFileSync(join(bin, "az.cmd"), '@"%~dp0az.exe" %*\r\n');
  const answer = (items: Item[]) => {
    const answers = host.answers(items);
    answers.forEach(([, reply], index) => {
      const path = join(bin, `answer-${index}`);
      writeFileSync(`${path}.next`, typeof reply === "string" ? reply : JSON.stringify(reply));
      renameSync(`${path}.next`, path);
    });
    writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  };
  answer(ITEMS);
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd: home });
  execFileSync("git", ["remote", "add", "origin", host.remote], { cwd: home });
  if (host.template) {
    mkdirSync(join(home, host.template), { recursive: true });
    writeFileSync(
      join(home, host.template, "bug.md"),
      "---\nname: Bug report\ntitle: '[Bug]'\nlabels: [bug]\n---\nSteps",
    );
  }
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const lines = (name: string) => {
    const path = join(bin, name);
    return existsSync(path) ? readFileSync(path, "utf8").split("\n").filter(Boolean) : [];
  };
  return {
    home,
    env: { PATH: `${bin}${delimiter}${process.env.PATH}` },
    answer,
    calls: () => lines("calls"),
    inputs: () => lines("inputs"),
  };
}

for (const host of HOSTS)
  test(`FORGE-14: ${host.name} issues are browsed, filtered, filed, edited, commented on, closed and linked`, async ({
    launch,
  }) => {
    const { home, env, answer, calls, inputs } = checkout(host);
    const app = await launch(home, env);
    const { page } = app;
    try {
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
      await page.keyboard.press("ControlOrMeta+k");
      await page.keyboard.type("Show issues");
      await page.keyboard.press("Enter");
      const region = page.getByRole("region", { name: "Pull requests and issues" });
      const pick = (name: string) => region.getByRole("combobox", { name, exact: true });
      const crash = region.getByRole("button", { name: /#9 Crash on start/ });
      const slow = region.getByRole("button", { name: /#10 Slow list/ });
      await expect(crash).toContainText("ann · bob · bug");
      await expect(slow).toBeVisible();

      // Filters narrow the list, and a named view brings them back.
      await pick("Assignee").selectOption("bob");
      await expect(slow).toHaveCount(0);
      await pick("Label").selectOption("bug");
      await region.getByRole("textbox", { name: "View name" }).fill("Bob's bugs");
      await region.getByRole("button", { name: "Save view" }).click();
      await pick("Assignee").selectOption("");
      await pick("Label").selectOption("ui");
      await expect(crash).toHaveCount(0);
      await pick("Saved views").selectOption("Bob's bugs");
      await expect(pick("Assignee")).toHaveValue("bob");
      await expect(pick("Label")).toHaveValue("bug");
      await expect(crash).toBeVisible();
      await expect(slow).toHaveCount(0);

      /** Runs `step` and checks the one write it makes. */
      const writes = async (what: keyof Host["writes"], step: () => Promise<void>, says: RegExp) => {
        const { call, sent: body } = host.writes[what];
        const [before, heard] = [calls().length, inputs().length];
        await step();
        await expect(region.getByRole("status").filter({ hasText: says })).toBeVisible();
        const made = calls().slice(before);
        expect(
          made.filter((each) => call.test(each)),
          `${what}: ${made.join("\n")}`,
        ).toHaveLength(1);
        // The list may be read again meanwhile, and `az` takes the body of a read from a file as well.
        const sent = inputs().slice(heard);
        if (typeof body === "string") expect(sent).toContain(body);
        else if (body !== undefined) expect(sent.map((each) => JSON.parse(each))).toContainEqual(body);
      };

      await region.getByRole("button", { name: "New issue" }).click();
      const form = region.getByRole("group", { name: "New issue" });
      if (host.template) {
        await form.getByLabel("Template").selectOption("Bug report");
        await expect(form.getByLabel("Issue description")).toHaveValue("Steps");
      } else {
        await expect(form.getByLabel("Template")).toHaveCount(0);
        await form.getByLabel("Issue title").fill("[Bug]");
      }
      await expect(form.getByLabel("Issue title")).toHaveValue("[Bug]");
      await writes("create", () => form.getByRole("button", { name: "File issue" }).click(), /^Filed: /);
      await expect(form.getByRole("status")).toContainText(host.page(11));
      await form.getByRole("button", { name: "Close" }).click();

      await crash.click();
      const detail = region.getByRole("article", { name: "#9" });
      await expect(detail).toContainText("It stops");
      const comments = detail.getByRole("list", { name: "Comments", exact: true });
      await expect(comments).toContainText("Same here");
      const button = (name: string) => detail.getByRole("button", { name, exact: true });
      const type = (name: string, text: string) => detail.getByRole("textbox", { name, exact: true }).fill(text);
      await type("Title", "Crash at start");
      await writes("rename", () => button("Rename").click(), /Renamed/);
      await button("Edit description").click();
      await type("Description", "Tap twice");
      await writes("body", () => button("Save description").click(), /Saved the description/);
      await type("Assignee", "dan");
      await writes("assign", () => button("Assign").click(), /Assigned|Changed the assignees/);
      await writes("unassign", () => button("Remove bob").click(), /no longer assigned|Removed the assignee/);
      await type("Label", "ui");
      await writes("label", () => button("Add").click(), /Added the label/);
      await type("Comment", "Seen");
      await writes("comment", () => button("Comment").click(), /Commented/);
      const reactions = page.getByRole("menuitem");
      const react = () => comments.getByRole("button", { name: "React", exact: true }).click();
      const heart = async () => {
        await react();
        await page.getByRole("menuitem", { name: "Heart", exact: true }).click();
      };
      await writes("react", heart, /Reacted/);
      // Azure Boards has no rocket and no eyes, so the menu does not offer what the host would refuse.
      const faces = ["+1", "-1", "Laugh", "Hooray", "Confused", "Heart"];
      if (host.tool !== "az") faces.push("Rocket", "Eyes");
      await react();
      await expect(reactions).toHaveCount(faces.length);
      for (const name of faces) await expect(page.getByRole("menuitem", { name, exact: true })).toBeVisible();
      await page.keyboard.press("Escape");

      // Closing asks first; what is closed opens again.
      const more = async (name: string) => {
        await button("More").click();
        await page.getByRole("menuitem", { name, exact: true }).click();
      };
      const before = calls().length;
      await more("Close");
      const ask = region.getByRole("alertdialog", { name: "Close #9?" });
      await expect(ask).toBeVisible();
      expect(
        calls()
          .slice(before)
          .filter((each) => host.writes.close.call.test(each)),
      ).toEqual([]);
      const confirm = () => ask.getByRole("button", { name: "Confirm" }).click();
      await writes("close", confirm, /Closed|Moved #9 to Done/);

      // Linking reads the issue again, which the host has closed by now.
      answer(ITEMS.map((item) => ({ ...item, closed: item.number === 9 })));
      await button("Link to this session").click();
      await expect(button("Linked to this session")).toBeDisabled();
      expect(readIndex(home).at(-1)?.links).toEqual([["issue", 9]]);
      expect(await invoke(page, "forge_links", { id: "a" })).toEqual([
        expect.objectContaining({ kind: "issue", number: 9, title: "Crash on start", url: host.page(9) }),
      ]);
      await expect(detail.getByText("Closed", { exact: true })).toBeVisible();
      await writes("reopen", () => more("Reopen"), /Reopened|Moved #9 to To Do/);
    } finally {
      await app.quit();
    }
  });

test("FORGE-14: an Azure DevOps work item moves to any state of its type", async ({ launch }) => {
  const host = HOSTS.find(({ tool }) => tool === "az")!;
  const { home, env, calls } = checkout(host);
  const app = await launch(home, env);
  const { page } = app;
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("Show issues");
    await page.keyboard.press("Enter");
    const region = page.getByRole("region", { name: "Pull requests and issues" });
    // A pasted link of a work item opens it.
    const filter = region.getByRole("textbox", { name: "Filter" });
    await filter.fill(host.page(9));
    await filter.press("Enter");
    const state = region.getByRole("combobox", { name: "Issue state" });
    await expect(state).toHaveValue("To Do");
    await expect(state.getByRole("option")).toHaveText(["To Do", "Doing", "Done"]);
    await state.selectOption("Doing");
    await expect(region.getByRole("status").filter({ hasText: "Moved #9 to Doing." })).toBeVisible();
    expect(calls().filter((call) => call.startsWith("boards work-item update --id 9 --state Doing "))).toHaveLength(1);
  } finally {
    await app.quit();
  }
});

test("FORGE-14: a paired device writes to the host only with source-control:write", async ({ launch }) => {
  const { home, env, calls } = checkout(HOSTS[0]!);
  const app = await launch(home, env);
  try {
    const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
    const api = `http://127.0.0.1:${on.port}/client/v1`;
    const post = async (path: string, body: unknown, token?: string) => {
      const answer = await fetch(`${api}/${path}`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
        body: JSON.stringify(body),
      });
      return { status: answer.status, ...((await answer.json()) as { result?: unknown; error?: unknown }) };
    };
    const device = async (scopes: string[]) => {
      const made = (await invoke(app.page, "client_access_pair", {
        label: "Phone",
        scopes,
        address: null,
      })) as PairingTicket_Serialize;
      const paired = await post("pair", { code: made.code, label: "Phone", bearer: true });
      expect(paired.status).toBe(200);
      const { token } = paired.result as { token: string };
      return (method: string, body: unknown) => post(`call/${method}`, body, token);
    };
    const list = { scope: { session: "a" }, kind: "issues", query: {} };
    const comment = { id: "a", kind: "issues", number: 9, action: { type: "comment", body: "Seen" }, confirm: null };
    const issue = { scope: { session: "a" }, input: { title: "[Bug]", body: "Steps", labels: ["bug"] } };
    const written = () => calls().filter((call) => /^issue (create|comment)/.test(call));

    const reader = await device(["orchestration:read", "orchestration:operate"]);
    expect(await reader("forge_query", list)).toMatchObject({ status: 200, result: [{ number: 9 }, { number: 10 }] });
    for (const [method, body] of [
      ["forge_act", comment],
      ["forge_issue_create", issue],
    ] as const)
      expect(await reader(method, body), method).toMatchObject({
        status: 403,
        error: { code: "scope", scope: "source-control:write" },
      });
    expect(written()).toEqual([]);

    const writer = await device(["orchestration:read", "source-control:write"]);
    expect(await writer("forge_act", comment)).toMatchObject({ status: 200, result: { done: true } });
    expect(await writer("forge_issue_create", issue)).toMatchObject({
      status: 200,
      result: { url: "https://github.com/me/api/issues/11" },
    });
    // Closing still asks the person who holds the device first.
    const close = { ...comment, action: { type: "close" } };
    expect(await writer("forge_act", close)).toMatchObject({ status: 200, result: { done: false } });
    expect(written()).toEqual(["issue comment 9 --body=Seen", "issue create --title=[Bug] --body=Steps --label=bug"]);
    expect(calls().filter((call) => call.startsWith("issue close"))).toEqual([]);
  } finally {
    await app.quit();
  }
});
