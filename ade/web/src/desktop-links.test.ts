// WIN-20..22 and CHAT-83/84: what an `agent://` link leads to, decided without a window.
import { describe, expect, test } from "vitest";
import {
  agentFor,
  decideNewThreadLink,
  draftOf,
  LINK_FAILED,
  makeSequence,
  modelChoiceFor,
  modelNote,
  pendingPrompts,
  projectsOf,
  providerNote,
  readLink,
  readPairing,
  type LinkWorld,
} from "./desktop-links";
import { pairingLink, parseNewThreadLink, type NewThreadLink } from "./desktop-prompt-link";
import { nameProblem } from "./environment-model";

const sessions = [
  { id: "7", project: "/work/widgets" },
  { id: "8", project: "/work/gadgets" },
];

function world(more: Partial<LinkWorld> = {}): LinkWorld {
  const remotes: Record<string, { host: string; owner: string; name: string }> = {
    "/work/widgets": { host: "github.com", owner: "Example", name: "Widgets" },
    "/work/widgets-again": { host: "GitHub.com", owner: "example", name: "widgets" },
    "/work/gadgets": { host: "gitlab.com", owner: "group/sub", name: "gadgets" },
  };
  return {
    sessions,
    currentProject: null,
    projects: async () => [
      { name: "widgets", path: "/work/widgets" },
      { name: "widgets-again", path: "/work/widgets-again" },
      { name: "gadgets", path: "/work/gadgets" },
      { name: "notes", path: "/work/notes" },
    ],
    remoteOf: async (project) => remotes[project] ?? null,
    pullRequestsOf: async (session) => (session === "7" ? [{ number: 12 }] : []),
    ...more,
  };
}

function link(search: string): NewThreadLink {
  const parsed = parseNewThreadLink(search);
  if (!parsed.ok) throw new Error(parsed.error);
  return parsed.value;
}

describe("reading a link", () => {
  test("a malformed link opens nothing and says the draft and the session are untouched", () => {
    for (const raw of [
      "",
      "agent://",
      "agent://nowhere",
      "agent://new/extra?prompt=x",
      "https://example.com",
      "agent://threads/",
    ]) {
      const read = readLink(raw, sessions);
      expect(read.kind, raw).toBe("problem");
      if (read.kind !== "problem") continue;
      expect(read.title).toBe(LINK_FAILED);
      expect(read.message).toContain("Nothing was changed");
    }
  });

  test("a new-session link is refused with the reason when its prompt or repository cannot be read", () => {
    const tooLong = readLink(`agent://new?prompt=${"x".repeat(8001)}`, sessions);
    expect(tooLong).toMatchObject({ kind: "problem", title: LINK_FAILED });
    expect(tooLong.kind === "problem" && tooLong.message).toMatch(
      /longer than 8,000 characters.*Nothing was changed\.$/,
    );
    const host = readLink("agent://new?prompt=fix&repo=https://evil.example/owner/name", sessions);
    expect(host.kind === "problem" && host.message).toBe(
      "This link names a repository Agent cannot read. Nothing was changed.",
    );
    const hidden = readLink(`agent://new?prompt=${encodeURIComponent("\u200b\u200b")}`, sessions);
    expect(hidden.kind === "problem" && hidden.message).toMatch(/only hidden characters/);
  });

  test("a session link opens only a session of this window", () => {
    expect(readLink("agent://threads/7", sessions)).toEqual({
      kind: "thread",
      session: "7",
      prompt: null,
      promptProblem: null,
    });
    const missing = readLink("agent://threads/99?prompt=hello", sessions);
    expect(missing.kind === "problem" && missing.message).toContain("not on this computer");
  });

  test("a session link's prompt is cleaned and counted; one that cannot be used still opens the session", () => {
    const read = readLink(`agent://threads/7?prompt=${encodeURIComponent("fix\u200b it")}`, sessions);
    expect(read).toEqual({
      kind: "thread",
      session: "7",
      prompt: { text: "fix it", hiddenCharacters: 1 },
      promptProblem: null,
    });
    const long = readLink(`agent://threads/7?prompt=${"x".repeat(8001)}`, sessions);
    expect(long).toMatchObject({ kind: "thread", session: "7", prompt: null });
    expect(long.kind === "thread" && long.promptProblem).toMatch(/longer than 8,000.*draft is as it was\.$/);
  });

  test("a pairing link carries its address", () => {
    expect(readLink("agent://pair?url=https%3A%2F%2Fstudio.tail1234.ts.net%2Fpair%23token", sessions)).toEqual({
      kind: "pair",
      url: "https://studio.tail1234.ts.net/pair#token",
    });
  });
});

describe("where a new-session link opens", () => {
  test("without a repository it is a session without a project", async () => {
    expect(await decideNewThreadLink(link("?prompt=hello"), world())).toEqual({ kind: "scratch" });
  });

  test("with a repository one of the projects has, it is a new session there, the current project first", async () => {
    const asked = link("?prompt=hello&repo=example/widgets");
    expect(await decideNewThreadLink(asked, world())).toEqual({
      kind: "draft",
      project: { name: "widgets", path: "/work/widgets" },
    });
    expect(await decideNewThreadLink(asked, world({ currentProject: "/work/widgets-again" }))).toEqual({
      kind: "draft",
      project: { name: "widgets-again", path: "/work/widgets-again" },
    });
    const nested = link("?prompt=hello&repo=https://gitlab.com/group/sub/gadgets");
    expect(await decideNewThreadLink(nested, world())).toMatchObject({ kind: "draft", project: { name: "gadgets" } });
  });

  test("with a repository no project has, the person decides", async () => {
    const decision = await decideNewThreadLink(link("?prompt=hello&repo=example/other"), world());
    expect(decision).toEqual({
      kind: "missing-repository",
      repository: { host: "github.com", path: "example/other", url: "https://github.com/example/other" },
    });
  });

  test("a project whose remote cannot be read is not the repository", async () => {
    const failing = world({
      remoteOf: async () => {
        throw new Error("git is missing");
      },
    });
    const repository = { host: "github.com", path: "example/widgets", url: "https://github.com/example/widgets" };
    expect(await projectsOf(repository, failing)).toEqual([]);
    expect(await decideNewThreadLink(link("?prompt=x&repo=example/widgets"), failing)).toMatchObject({
      kind: "missing-repository",
    });
  });

  test("a pull request opens the session that already works on it", async () => {
    expect(await decideNewThreadLink(link("?pr=example/widgets%2312&prompt=review"), world())).toEqual({
      kind: "session",
      session: "7",
    });
  });

  test("a pull request no session works on is never started without asking", async () => {
    const decision = await decideNewThreadLink(link("?pr=https://github.com/example/widgets/pull/13"), world());
    expect(decision).toMatchObject({
      kind: "pull-request",
      project: { path: "/work/widgets" },
      pullRequest: { number: 13, url: "https://github.com/example/widgets/pull/13" },
    });
    expect(await decideNewThreadLink(link("?pr=example/other%231"), world())).toMatchObject({
      kind: "missing-repository",
    });
  });

  test("a session of another project with the same pull request number is not it", async () => {
    const decision = await decideNewThreadLink(
      link("?pr=example/widgets%2312"),
      world({ pullRequestsOf: async (session) => (session === "8" ? [{ number: 12 }] : []) }),
    );
    expect(decision.kind).toBe("pull-request");
  });
});

describe("the draft a link fills", () => {
  test("is the prompt, and for a pull request without a checkout also its address", () => {
    expect(draftOf(link("?prompt=hello"), true)).toEqual({ text: "hello", hiddenCharacters: 0 });
    const pullRequest = link(`?pr=example/widgets%2312&prompt=${encodeURIComponent("review\u200b it")}`);
    expect(draftOf(pullRequest, false)).toEqual({ text: "review it", hiddenCharacters: 1 });
    expect(draftOf(pullRequest, true)).toEqual({
      text: "review it\n\nhttps://github.com/example/widgets/pull/12",
      hiddenCharacters: 1,
    });
    expect(draftOf(link("?pr=example/widgets%2312"), false)).toBeNull();
    expect(draftOf(link("?pr=example/widgets%2312"), true)?.text).toBe("https://github.com/example/widgets/pull/12");
  });
});

describe("a link's provider and model", () => {
  const agents = [
    { name: "Claude", command: ["claude"] },
    { name: "codex", command: ["codex", "--acp"] },
  ];
  test("the provider is an agent this window can start, by name", () => {
    expect(agentFor("claude", agents)).toBe(agents[0]);
    expect(agentFor("codex", agents)).toBe(agents[1]);
    expect(agentFor("gemini", agents)).toBeNull();
    expect(agentFor(null, agents)).toBeNull();
    expect(providerNote("gemini")).toBe(
      "The link asked for gemini, which is not set up here, so your default agent is used.",
    );
  });

  test("the model is a choice of the model picker, by value and then by name", () => {
    const choices = [
      { value: "opus-5", name: "Opus 5" },
      { value: "sonnet-5", name: "Sonnet 5" },
    ];
    expect(modelChoiceFor("sonnet-5", choices)).toBe(choices[1]);
    expect(modelChoiceFor("OPUS-5", choices)).toBe(choices[0]);
    expect(modelChoiceFor("sonnet 5", choices)).toBe(choices[1]);
    expect(modelChoiceFor("haiku", choices)).toBeNull();
    expect(modelNote("haiku", "claude")).toBe(
      "The link asked for haiku, which claude does not offer here, so its default model is used.",
    );
  });
});

describe("a pairing link", () => {
  test("names a computer by its Tailscale machine name", () => {
    expect(readPairing("https://studio.tail1234.ts.net/pair#token", nameProblem)).toEqual({
      ok: true,
      kind: "machine",
      origin: "https://studio.tail1234.ts.net",
      machine: "studio",
    });
    expect(readPairing("http://studio:3773", nameProblem)).toMatchObject({ ok: true, origin: "http://studio:3773" });
  });

  test("is refused, with what to do, when it names an address or nothing usable", () => {
    for (const url of ["http://192.168.1.20:3773", "http://[::1]:3773", "ftp://studio", "not a url", "http://local"]) {
      const pairing = readPairing(url, nameProblem);
      expect(pairing.ok, url).toBe(false);
      expect(!pairing.ok && pairing.problem).toMatch(/Nothing was added\. You can add a computer by name in Settings/);
    }
  });
});

describe("a pairing link with a one-time code", () => {
  const code = "WXYZ23456789";

  test("leads to that computer at the link's own address, an IP address and a port too", () => {
    for (const origin of [
      "https://studio.tail1234.ts.net",
      "https://192.168.1.20:8443",
      "http://100.101.102.103:3773",
      "http://127.0.0.1:41234",
    ]) {
      const paired = { ok: true, kind: "code", origin, code };
      expect(readPairing(`${origin}/pair#token=${code}`, nameProblem)).toEqual(paired);
      expect(readPairing(`${origin}/pair?token=${code}`, nameProblem)).toEqual(paired);
    }
  });

  test("is refused before anything is asked where the code would cross a network in the clear, or does not read", () => {
    const problem = (url: string) => {
      const pairing = readPairing(url, nameProblem);
      return pairing.ok ? "" : pairing.problem;
    };
    expect(problem(`http://192.168.1.20:3773/pair#token=${code}`)).toMatch(/^Plain http would send/);
    expect(problem("https://studio.tail1234.ts.net/pair#token=nonsense")).toMatch(/pairing code does not read/);
  });

  test("is the link an invitation copies", () => {
    const link = readLink(pairingLink("https://studio.tail1234.ts.net", "WXYZ-2345-6789"), sessions);
    expect(link).toEqual({ kind: "pair", url: `https://studio.tail1234.ts.net/pair#token=${code}` });
    expect(link.kind === "pair" && readPairing(link.url, nameProblem)).toMatchObject({ kind: "code", code });
  });
});

describe("prompts waiting for their composer", () => {
  test("a prompt is taken once, by its own session, and watchers hear of it", () => {
    pendingPrompts.clear();
    let heard = 0;
    const stop = pendingPrompts.subscribe(() => heard++);
    const waiting = { prompt: { text: "hello", hiddenCharacters: 0 }, model: null, provider: null, notes: [] };
    pendingPrompts.put("7", waiting);
    expect(heard).toBe(1);
    expect(pendingPrompts.peek("8")).toBeUndefined();
    expect(pendingPrompts.peek("7")).toBe(waiting);
    expect(pendingPrompts.take("7")).toBe(waiting);
    expect(pendingPrompts.take("7")).toBeUndefined();
    stop();
    pendingPrompts.put("7", waiting);
    expect(heard).toBe(1);
    pendingPrompts.clear();
  });
});

describe("links are opened one at a time, in the order they arrived", () => {
  test("a link that waits holds the ones behind it, and a failing one does not stop them", async () => {
    const order: string[] = [];
    let release = () => {};
    const sequence = makeSequence<string>(async (item) => {
      order.push(`start ${item}`);
      if (item === "first") await new Promise<void>((resolve) => (release = resolve));
      if (item === "second") throw new Error("refused");
      order.push(`end ${item}`);
    });
    const first = sequence.push(["first", "second"]);
    const later = sequence.push(["third"]);
    await Promise.resolve();
    expect(order).toEqual(["start first"]);
    expect(sequence.idle).toBe(false);
    release();
    await Promise.all([first, later]);
    expect(order).toEqual(["start first", "end first", "start second", "start third", "end third"]);
    expect(sequence.idle).toBe(true);
  });
});
