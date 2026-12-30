import { describe, expect, test } from "vitest";
import {
  PROMPT_LINK_MAX_PROMPT_LENGTH,
  buildNewThreadLink,
  buildThreadLink,
  parseAppLink,
  parseNewThreadLink,
  promptLinkFor,
  sanitizeLinkedPrompt,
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
});

describe("agent://new", () => {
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

describe("an agent:// link", () => {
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
