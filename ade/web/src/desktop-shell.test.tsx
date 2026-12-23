// The shell's commands and the questions a link may ask (CHAT-83, WIN-20).
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { DESKTOP_COMMANDS, isDesktopCommand, LinkQuestionBody, linkQuestion, runDesktopCommand } from "./desktop-shell";

/** The buttons of a markup, in order: each one's text, with " (disabled)" where it cannot be used. */
function buttons(html: string): string[] {
  return [...html.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(
    ([, attributes = "", inner = ""]) =>
      `${inner.replace(/<[^>]+>/g, "")}${/\sdisabled=""/.test(attributes) ? " (disabled)" : ""}`,
  );
}

describe("the shell's commands", () => {
  test("are the thirteen keys.ts commands of the contract, and no other id is taken", () => {
    expect([...DESKTOP_COMMANDS].sort()).toEqual(
      [
        "desktop::CopyPromptLink",
        "desktop::CopyPromptLinkWithContext",
        "desktop::CopyReference",
        "desktop::CustomFrontend",
        "desktop::ForceReload",
        "desktop::PasteAsText",
        "desktop::Reload",
        "desktop::RestoreFrontend",
        "desktop::ToggleDevTools",
        "desktop::ToggleFullScreen",
        "desktop::ZoomIn",
        "desktop::ZoomOut",
        "desktop::ZoomReset",
      ].sort(),
    );
    expect(isDesktopCommand("desktop::ZoomIn")).toBe(true);
    expect(isDesktopCommand("ade::CloseTab")).toBe(false);
    expect(runDesktopCommand("ade::CloseTab", { session: null })).toBe(false);
    expect(runDesktopCommand("desktop::Unknown", { session: "7" })).toBe(false);
  });
});

describe("what a link asks before it opens anything", () => {
  const repository = { host: "github.com", path: "example/widgets", url: "https://github.com/example/widgets" };

  test("a repository that is not here: clone it or go on without a project", () => {
    const asked = linkQuestion({ kind: "missing-repository", repository, destination: "~/widgets" });
    expect(asked.title).toBe("You don't have example/widgets");
    expect(asked.body).toBe("Clone it to ~/widgets to work on it here, or start without a project.");
    expect(asked.actions).toEqual([
      { label: "Clone example/widgets", answer: "clone", primary: true },
      { label: "Use without project", answer: "without", primary: false },
    ]);
    const other = linkQuestion({
      kind: "missing-repository",
      repository: { host: "gitlab.com", path: "group/gadgets", url: "https://gitlab.com/group/gadgets" },
      destination: "~/gadgets",
    });
    expect(other.title).toBe("You don't have gitlab.com/group/gadgets");
  });

  test("a pull request: a session is started only on a yes, and no branch is checked out", () => {
    const asked = linkQuestion({
      kind: "pull-request",
      project: { name: "widgets", path: "/work/widgets" },
      pullRequest: { repository, number: 12, url: "https://github.com/example/widgets/pull/12" },
    });
    expect(asked.title).toBe("Work on example/widgets#12?");
    expect(asked.body).toMatch(/starts a new session in widgets, linked to the pull request/);
    expect(asked.body).toMatch(/Nothing is sent\. Agent does not check out the pull request's branch/);
    expect(asked.actions).toEqual([{ label: "Start session", answer: "start", primary: true }]);
  });

  test("a pairing link: the computer is added by its machine name, with the link's scheme shown", () => {
    const asked = linkQuestion({ kind: "pair", origin: "http://studio:3773", machine: "studio" });
    expect(asked.title).toBe("Add the computer at http://studio:3773?");
    expect(asked.body).toMatch(/adds studio to your environments by its Tailscale machine name/);
    expect(asked.actions).toEqual([{ label: "Add computer", answer: "add", primary: true }]);
  });

  test("a pairing link with a code: what the link allows is said, and that a yes turns linking on", () => {
    const asked = linkQuestion({ kind: "link", origin: "https://box.example.ts.net", off: false });
    expect(asked.title).toBe("Link the computer at https://box.example.ts.net?");
    expect(asked.body).toMatch(/start sessions there, which ask before commands.*only if you trust whoever made it\.$/);
    expect(asked.actions).toEqual([{ label: "Link computer", answer: "link", primary: true }]);
    expect(linkQuestion({ kind: "link", origin: "https://box.example.ts.net", off: true }).body).toMatch(
      /Linked environments are off on this computer\. Continuing turns them on\.$/,
    );
  });

  test("every question can be backed out of", () => {
    const asked = linkQuestion({ kind: "missing-repository", repository, destination: "~/widgets" });
    const html = renderToStaticMarkup(
      <LinkQuestionBody body={asked.body} actions={asked.actions} onAnswer={() => {}} />,
    );
    expect(buttons(html)).toEqual(["Cancel", "Clone example/widgets", "Use without project"]);
    expect(html).toContain("Clone it to ~/widgets to work on it here, or start without a project.");
  });
});
