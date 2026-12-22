import { describe, expect, test } from "vitest";
import {
  PROMPT_LINK_MAX_PROMPT_LENGTH,
  buildNewThreadLink,
  buildThreadLink,
  pairingOrigin,
  parseAppLink,
  parseNewThreadLink,
  parseThreadLinkPrompt,
  promptLinkFor,
  promptLinkRepositoryName,
  readPullRequestUrl,
  readRepositoryUrl,
  sanitizeLinkedPrompt,
  trimMessageText,
} from "./desktop-prompt-link";

const query = (params: Record<string, string>) => `?${new URLSearchParams(params)}`;

describe("a linked prompt", () => {
  test("keeps what a person can read and counts what they cannot", () => {
    expect(sanitizeLinkedPrompt("fix\u200B the\u200E build\uFEFF")).toEqual({
      text: "fix the build",
      hiddenCharacters: 3,
    });
    // Tag characters spell instructions no font draws.
    expect(sanitizeLinkedPrompt("hi\u{E0041}\u{E0042}")).toEqual({ text: "hi", hiddenCharacters: 2 });
    expect(sanitizeLinkedPrompt("a\r\nb\rc\u2028d")).toEqual({ text: "a\nb\nc\nd", hiddenCharacters: 0 });
  });

  test("keeps a joiner inside an emoji and removes one anywhere else", () => {
    const family = "\u{1F468}\u200D\u{1F469}\u200D\u{1F467}";
    expect(sanitizeLinkedPrompt(family)).toEqual({ text: family, hiddenCharacters: 0 });
    expect(sanitizeLinkedPrompt("a\u200Db")).toEqual({ text: "ab", hiddenCharacters: 1 });
  });

  test("is trimmed as a sent message is", () => {
    expect(trimMessageText("\n\n  one line  ")).toBe("one line");
    expect(trimMessageText("  first\nsecond  ")).toBe("  first\nsecond");
    expect(trimMessageText("  /plan\nnow")).toBe("/plan\nnow");
  });
});

describe("agent://new", () => {
  test("carries a prompt, and a provider and model when named", () => {
    const link = parseNewThreadLink(query({ prompt: "fix it", provider: " Codex ", model: " gpt-5 " }));
    expect(link).toEqual({
      ok: true,
      value: {
        kind: "new",
        prompt: { text: "fix it", hiddenCharacters: 0 },
        repository: null,
        provider: "codex",
        model: "gpt-5",
      },
    });
  });

  test("names a repository in short or full form", () => {
    const short = parseNewThreadLink(query({ prompt: "p", repo: "rokartur/agent.git" }));
    expect(short.ok && short.value.kind === "new" && short.value.repository).toEqual({
      host: "github.com",
      path: "rokartur/agent",
      url: "https://github.com/rokartur/agent",
    });
    const full = parseNewThreadLink(query({ prompt: "p", repo: "https://gitlab.com/group/sub/project" }));
    expect(full.ok && full.value.kind === "new" && full.value.repository?.path).toBe("group/sub/project");
  });

  test("names a pull request, with or without a prompt", () => {
    const short = parseNewThreadLink(query({ pr: "rokartur/agent#635" }));
    expect(short).toEqual({
      ok: true,
      value: {
        kind: "pull-request",
        prompt: null,
        pullRequest: {
          number: 635,
          url: "https://github.com/rokartur/agent/pull/635",
          repository: { host: "github.com", path: "rokartur/agent", url: "https://github.com/rokartur/agent" },
        },
      },
    });
    expect(parseNewThreadLink(query({ pr: "rokartur/agent/635", prompt: "review" })).ok).toBe(true);
    expect(parseNewThreadLink(query({ pr: "https://gitlab.com/g/p/-/merge_requests/7" })).ok).toBe(true);
  });

  test("is refused with the reason when it cannot be read", () => {
    const refused = (params: Record<string, string>) => {
      const link = parseNewThreadLink(query(params));
      return link.ok ? "opened" : link.error;
    };
    expect(refused({})).toBe("This link has no prompt.");
    expect(refused({ prompt: "   " })).toBe("This link has no prompt.");
    expect(refused({ prompt: "x".repeat(PROMPT_LINK_MAX_PROMPT_LENGTH + 1) })).toBe(
      "This prompt is longer than 8,000 characters, so Agent did not open it.",
    );
    expect(refused({ prompt: "x".repeat(PROMPT_LINK_MAX_PROMPT_LENGTH) })).toBe("opened");
    expect(refused({ prompt: "\u200B\u200B" })).toBe(
      "This prompt had only hidden characters, so it may be malicious. Agent did not open it.",
    );
    // A host Agent's source control views do not read.
    expect(refused({ prompt: "p", repo: "https://git.example.com/a/b" })).toBe(
      "This link names a repository Agent cannot read.",
    );
    expect(refused({ prompt: "p", repo: "http://github.com/a/b" })).toBe(
      "This link names a repository Agent cannot read.",
    );
    expect(refused({ prompt: "p", repo: "https://user:pw@github.com/a/b" })).toBe(
      "This link names a repository Agent cannot read.",
    );
    expect(refused({ prompt: "p", repo: "../etc" })).toBe("This link names a repository Agent cannot read.");
    expect(refused({ pr: "https://git.example.com/a/b/pull/1" })).toBe(
      "This link names a pull request Agent cannot read.",
    );
    expect(refused({ pr: "rokartur/agent#0" })).toBe("This link names a pull request Agent cannot read.");
  });
});

describe("source control addresses", () => {
  test("a repository is its host and path, nothing deeper", () => {
    expect(readRepositoryUrl("https://www.github.com/a/b/")?.url).toBe("https://github.com/a/b");
    expect(readRepositoryUrl("https://github.com/a/b/issues/1")).toBeNull();
    expect(readRepositoryUrl("https://github.com/a")).toBeNull();
    expect(readRepositoryUrl("https://github.com/a/b?tab=readme")).toBeNull();
    expect(readRepositoryUrl("https://github.com:8443/a/b")).toBeNull();
    expect(readRepositoryUrl("https://github.com/a/..")).toBeNull();
    expect(readRepositoryUrl("https://git.example.com/a/b", ["git.example.com"])?.host).toBe("git.example.com");
  });

  test("a pull request is read by each host's own page path", () => {
    expect(readPullRequestUrl("https://github.com/a/b/pull/12")?.number).toBe(12);
    expect(readPullRequestUrl("https://bitbucket.org/a/b/pull-requests/3")?.number).toBe(3);
    expect(readPullRequestUrl("https://codeberg.org/a/b/pulls/4")?.number).toBe(4);
    expect(readPullRequestUrl("https://github.com/a/b/issues/12")).toBeNull();
    expect(readPullRequestUrl("https://github.com/a/b/pull/12/files")).toBeNull();
  });

  test("a repository is named by its path, with its host unless GitHub", () => {
    expect(promptLinkRepositoryName({ host: "github.com", path: "a/b", url: "" })).toBe("a/b");
    expect(promptLinkRepositoryName({ host: "gitlab.com", path: "a/b", url: "" })).toBe("gitlab.com/a/b");
  });
});

describe("a link the window builds", () => {
  test("round-trips its prompt and context", () => {
    const repository = { host: "github.com", path: "rokartur/agent", url: "https://github.com/rokartur/agent" };
    const link = buildNewThreadLink({ prompt: "fix & ship\nnow", repository, provider: "codex", model: "gpt-5" });
    expect(link).toBe("agent://new?prompt=fix+%26+ship%0Anow&repo=rokartur%2Fagent&provider=codex&model=gpt-5");
    const read = parseAppLink(link);
    expect(read?.kind).toBe("new");
    expect(parseNewThreadLink(read!.kind === "new" ? read!.search : "")).toEqual({
      ok: true,
      value: {
        kind: "new",
        prompt: { text: "fix & ship\nnow", hiddenCharacters: 0 },
        repository,
        provider: "codex",
        model: "gpt-5",
      },
    });
  });

  test("names a model only with its provider and writes another host's repository in full", () => {
    const repository = { host: "gitlab.com", path: "g/p", url: "https://gitlab.com/g/p" };
    expect(buildNewThreadLink({ prompt: "p", repository, model: "m" })).toBe(
      "agent://new?prompt=p&repo=https%3A%2F%2Fgitlab.com%2Fg%2Fp",
    );
  });

  test("is not made for a prompt that is empty or too long", () => {
    expect(promptLinkFor("  hi  ")).toBe("agent://new?prompt=hi");
    expect(promptLinkFor("   ")).toBeNull();
    expect(promptLinkFor("\u200B")).toBeNull();
    expect(promptLinkFor("x".repeat(PROMPT_LINK_MAX_PROMPT_LENGTH + 1))).toBeNull();
  });

  test("opens a session by its id", () => {
    expect(buildThreadLink("01J/a b")).toBe("agent://threads/01J%2Fa%20b");
    expect(parseAppLink(buildThreadLink("01J/a b", "continue"))).toEqual({
      kind: "thread",
      session: "01J/a b",
      search: "?prompt=continue",
    });
    expect(parseThreadLinkPrompt("?prompt=continue")).toEqual({
      ok: true,
      value: { text: "continue", hiddenCharacters: 0 },
    });
    expect(parseThreadLinkPrompt("")).toEqual({ ok: true, value: null });
  });
});

describe("an agent:// link", () => {
  test("is one of the three kinds the window opens", () => {
    expect(parseAppLink("agent://new?prompt=hi")).toEqual({ kind: "new", search: "?prompt=hi" });
    expect(parseAppLink("  agent://new/?prompt=hi ")).toEqual({ kind: "new", search: "?prompt=hi" });
    expect(parseAppLink("AGENT://threads/abc")).toEqual({ kind: "thread", session: "abc", search: "" });
    expect(parseAppLink("agent://pair?url=https%3A%2F%2Fstudio.tail.ts.net%2Fpair%23token")).toEqual({
      kind: "pair",
      url: "https://studio.tail.ts.net/pair#token",
    });
  });

  test("is refused when malformed", () => {
    for (const link of [
      "",
      "not a link",
      "https://example.com/new?prompt=hi",
      "agent://settings",
      "agent://newer?prompt=hi",
      "agent://new/extra?prompt=hi",
      "agent://threads",
      "agent://threads/",
      "agent://threads/a/b",
      "agent://threads/%E0%A4%A",
      "agent://pair",
      "agent://pair?url=",
      "agent://pair/x?url=https://a",
      "agent://user@new?prompt=hi",
      "agent://new:80?prompt=hi",
      "agent://new?prompt=hi#frag",
      "t3code://new?prompt=hi",
    ]) {
      expect(parseAppLink(link), link).toBeNull();
    }
  });

  test("shows the machine a pairing link names with its scheme", () => {
    expect(pairingOrigin("http://192.168.1.4:3773/pair#t")).toBe("http://192.168.1.4:3773");
    expect(pairingOrigin("https://studio.tail.ts.net/pair")).toBe("https://studio.tail.ts.net");
    expect(pairingOrigin("ssh://studio")).toBeNull();
    expect(pairingOrigin("nope")).toBeNull();
  });
});

test("CHAT-68: saved key references never leave through prompt links", () => {
  const chip = (root: string) =>
    "TEST_TOKEN (saved in `" + root + "0123456789abcdef0123456789abcdef`; read it inside commands and never print it)";
  const unix = chip("/tmp/example/secrets/files/");
  const win = chip("C:\\User data\\secrets\\files\\");
  expect(promptLinkFor(unix)).toBeNull();
  expect(promptLinkFor(unix + " Run " + win)).toBe("agent://new?prompt=Run");
  expect(buildNewThreadLink({ prompt: "Check" + " " + unix, provider: "local" })).toBe(
    "agent://new?prompt=Check+&provider=local",
  );
  expect(buildThreadLink("abc", win)).toBe("agent://threads/abc");
  expect(promptLinkFor("read secrets/files/README")).toBe("agent://new?prompt=read+secrets%2Ffiles%2FREADME");
});
