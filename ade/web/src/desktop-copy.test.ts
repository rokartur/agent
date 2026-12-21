// CHAT-85: "Copy prompt link", "Copy prompt link with repo and model" and "Copy session reference".
import type { ToastOptions } from "@rokartur/ui/toast-stack";
import { describe, expect, test } from "vitest";
import {
  copyPromptLink,
  copySessionReference,
  linkRepository,
  promptLinkProblem,
  REFERENCE_TOAST_MS,
  sessionReference,
  type CopyWorld,
} from "./desktop-copy";
import { parseAppLink, parseNewThreadLink } from "./desktop-prompt-link";

function world(more: Partial<CopyWorld> = {}) {
  const copied: string[] = [];
  const notices: ToastOptions[] = [];
  const copyWorld: CopyWorld = {
    draft: (session) => (session === "7" ? { text: "  fix the build\n", provider: "claude", model: "opus-5" } : null),
    remote: async () => ({ host: "github.com", owner: "example", name: "widgets" }),
    links: async () => [],
    write: async (text) => void copied.push(text),
    notify: (notice) => void notices.push(notice),
    ...more,
  };
  return { copyWorld, copied, notices };
}

/** What a copied prompt link asks for when it is opened again. */
function opened(link: string) {
  const app = parseAppLink(link);
  if (app?.kind !== "new") throw new Error(`not a new-session link: ${link}`);
  const parsed = parseNewThreadLink(app.search);
  if (!parsed.ok) throw new Error(parsed.error);
  return parsed.value;
}

describe("copy prompt link", () => {
  test("copies a link that opens the draft as a new session's prompt, and says nothing when it worked", async () => {
    const { copyWorld, copied, notices } = world();
    await copyPromptLink("7", false, copyWorld);
    expect(copied).toEqual(["agent://new?prompt=fix+the+build"]);
    expect(opened(copied[0]!)).toEqual({
      kind: "new",
      prompt: { text: "fix the build", hiddenCharacters: 0 },
      repository: null,
      provider: null,
      model: null,
    });
    expect(notices).toEqual([]);
  });

  test("with context it also carries the repository, the agent and the model, and nothing else", async () => {
    const { copyWorld, copied, notices } = world();
    await copyPromptLink("7", true, copyWorld);
    expect(opened(copied[0]!)).toEqual({
      kind: "new",
      prompt: { text: "fix the build", hiddenCharacters: 0 },
      repository: { host: "github.com", path: "example/widgets", url: "https://github.com/example/widgets" },
      provider: "claude",
      model: "opus-5",
    });
    expect([...new URL(copied[0]!).searchParams.keys()]).toEqual(["prompt", "repo", "provider", "model"]);
    expect(notices).toEqual([]);
  });

  test("a model without an agent, or a repository on a host the links do not know, is left out and said", async () => {
    const { copyWorld, copied, notices } = world({
      draft: () => ({ text: "fix", provider: null, model: "opus-5" }),
      remote: async () => ({ host: "git.internal.example", owner: "team", name: "widgets" }),
    });
    await copyPromptLink("7", true, copyWorld);
    expect(copied).toEqual(["agent://new?prompt=fix"]);
    expect(notices).toMatchObject([{ type: "info", title: "Prompt link copied" }]);
    expect(notices[0]!.description).toMatch(/no repository on a host Agent's links can name/);
  });

  test("copies nothing, and says why, without a session, a draft or room for the prompt", async () => {
    const cases: [string | null, Partial<CopyWorld>, RegExp][] = [
      [null, {}, /Open a session and write a prompt/],
      ["8", {}, /Open a session and write a prompt/],
      ["7", { draft: () => ({ text: " \n ", provider: null, model: null }) }, /Write a prompt in the composer first/],
      ["7", { draft: () => ({ text: "\u200b\u200b", provider: null, model: null }) }, /Write a prompt in the composer/],
      ["7", { draft: () => ({ text: "x".repeat(8001), provider: null, model: null }) }, /8,001 characters long.*8,000/],
    ];
    for (const [session, more, description] of cases) {
      const { copyWorld, copied, notices } = world(more);
      await copyPromptLink(session, true, copyWorld);
      expect(copied).toEqual([]);
      expect(notices).toMatchObject([{ type: "error", title: "Could not copy the prompt link" }]);
      expect(notices[0]!.description).toMatch(description);
      expect(notices[0]!.description).toMatch(/Nothing was copied\.$/);
    }
  });

  test("a clipboard that refuses is reported", async () => {
    const { copyWorld, notices } = world({
      write: async () => {
        throw new Error("Write permission denied.");
      },
    });
    await copyPromptLink("7", false, copyWorld);
    expect(notices).toMatchObject([
      {
        type: "error",
        title: "Could not copy the prompt link",
        description: "Error: Write permission denied. Nothing was copied.",
      },
    ]);
  });

  test("a prompt of exactly the limit fits", () => {
    expect(promptLinkProblem("x".repeat(8000))).toBeNull();
    expect(promptLinkProblem(`${"x".repeat(8000)}   \n`)).toBeNull();
  });
});

describe("copy session reference", () => {
  test("a session without a pull request copies the link that opens it", async () => {
    const { copyWorld, copied, notices } = world({
      links: async () => [{ kind: "issue", url: "https://github.com/e/w/issues/3" }],
    });
    await copySessionReference("7", copyWorld);
    expect(copied).toEqual(["agent://threads/7"]);
    expect(parseAppLink(copied[0]!)).toEqual({ kind: "thread", session: "7", search: "" });
    expect(notices).toEqual([
      { type: "success", title: "Session copied", description: "agent://threads/7", duration: REFERENCE_TOAST_MS },
    ]);
  });

  test("a session with a pull request copies the pull request's address", async () => {
    const links = async () => [
      { kind: "issue", url: "https://github.com/example/widgets/issues/3" },
      { kind: "pr", url: "https://github.com/example/widgets/pull/12" },
    ];
    expect(await sessionReference("7", links)).toEqual({
      kind: "pull-request",
      value: "https://github.com/example/widgets/pull/12",
    });
    const { copyWorld, copied, notices } = world({ links });
    await copySessionReference("7", copyWorld);
    expect(copied).toEqual(["https://github.com/example/widgets/pull/12"]);
    expect(notices).toMatchObject([{ type: "success", title: "PR link copied" }]);
  });

  test("links that cannot be read fall back to the session's own link", async () => {
    const failing = async () => {
      throw new Error("offline");
    };
    expect(await sessionReference("a b", failing)).toEqual({ kind: "session", value: "agent://threads/a%20b" });
  });

  test("failures name what was being copied", async () => {
    const refuse = async () => {
      throw new Error("denied");
    };
    const plain = world({ write: refuse });
    await copySessionReference("7", plain.copyWorld);
    expect(plain.notices).toMatchObject([{ type: "error", title: "Failed to copy session" }]);
    const linked = world({ write: refuse, links: async () => [{ kind: "pr", url: "https://github.com/e/w/pull/1" }] });
    await copySessionReference("7", linked.copyWorld);
    expect(linked.notices).toMatchObject([{ type: "error", title: "Failed to copy PR link" }]);
    const none = world();
    await copySessionReference(null, none.copyWorld);
    expect(none.copied).toEqual([]);
    expect(none.notices).toMatchObject([{ type: "error", title: "Failed to copy session" }]);
  });
});

describe("the repository a link names", () => {
  test("is the checkout's remote on a known host", () => {
    expect(linkRepository({ host: "github.com", owner: "example", name: "widgets" })?.url).toBe(
      "https://github.com/example/widgets",
    );
    expect(linkRepository({ host: "gitlab.com", owner: "group/sub", name: "gadgets" })?.path).toBe("group/sub/gadgets");
    expect(linkRepository({ host: "git.internal.example", owner: "team", name: "widgets" })).toBeNull();
    expect(linkRepository(null)).toBeNull();
  });
});
