// A session's side chats and forks in its thread details, rendered to a string, and where a row opens (CHAT-71,
// CHAT-72).
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";
import type { Related, Relations } from "./side-chat-bindings";
import { AgentTree, RelatedRows, compactTime, rowTarget } from "./side-chat-list";
import { sideChatPrefs } from "./side-chat-prefs";
import type { AgentRun } from "./thread-details-source";

const noop = () => {};
const html = (node: ReactNode) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    // A row's tooltip repeats its title.
    .replace(/<([a-z]+)[^>]*role="tooltip".*?(?=<li|<section|$)/g, " ")
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/\s+/g, " ")
    .trim();

const related = (over: Partial<Related>): Related => ({
  id: "x",
  title: "",
  kind: "side",
  archived: false,
  used: true,
  prompted: true,
  missing: false,
  ...over,
});

const lists = ({ context, side_chats, forks }: Relations) =>
  html(<RelatedRows context={context} rows={[...side_chats, ...forks]} onOpen={noop} />);

describe("a session's side chats and forks (CHAT-71)", () => {
  it("shows nothing for a session with no source and nothing made from it", () => {
    expect(lists({ context: null, side_chats: [], forks: [] })).toBe("");
  });

  it("lists side chats and forks in the store's order", () => {
    const markup = lists({
      context: null,
      side_chats: [related({ id: "a", title: "Why two slices?" }), related({ id: "b", archived: true })],
      forks: [related({ id: "f", kind: "fork", title: "Plan the cut fork" })],
    });
    expect(text(markup)).toBe("Why two slices? Side chat Archived Plan the cut fork");
    expect([...markup.matchAll(/data-branch="([^"]*)"/g)].map((found) => found[1])).toEqual(["a", "b", "f"]);
  });

  it("leads with the link back for a session that was made from another", () => {
    const markup = lists({
      context: related({ id: "s", kind: "fork", title: "Plan the cut" }),
      side_chats: [],
      forks: [],
    });
    expect(text(markup)).toBe("Plan the cut");
    expect(markup).toContain('aria-label="Forked from Plan the cut"');
  });

  it("names a fork's state when the sidebar knows it", () => {
    const markup = html(
      <RelatedRows
        rows={[related({ id: "f", kind: "fork", title: "Cut" })]}
        statusOf={() => "working"}
        onOpen={noop}
      />,
    );
    expect(text(markup)).toBe("Cut Working");
  });
});

it("a subagent's time stays short", () => {
  expect([999, 31_000, 119_000, 3_600_000, 5_400_000].map(compactTime)).toEqual(["0s", "31s", "1m", "1h", "1h 30m"]);
});

describe("the agents of a workflow", () => {
  const run = (over: Partial<AgentRun>): AgentRun => ({
    call: "c",
    title: "agent",
    status: "completed",
    steps: 0,
    members: [],
    children: [],
    ...over,
  });
  const tree = (status: AgentRun["status"]) =>
    html(
      <AgentTree
        provider=""
        stopOf={() => undefined}
        agent={run({
          title: "audit",
          status,
          members: [
            run({ call: "c/1", title: "find a", phase: "Find" }),
            run({ call: "c/2", title: "find b", phase: "Find", status: "failed" }),
            run({ call: "c/3", title: "fix a", phase: "Fix", status: "queued" }),
          ],
          children: [run({ call: "d", title: "nested" })],
        })}
      />,
    );

  it("shows them by phase while it runs, with how many are done", () => {
    expect(text(tree("running"))).toBe(
      "audit Running 1/3 agents Find 1/2 find a Completed find b Failed Fix 0/1 fix a Queued nested Completed",
    );
  });

  it("folds them once it ended", () => {
    expect(text(tree("completed"))).toBe("audit Completed 1/3 agents nested Completed");
  });
});

describe("where a row opens (CHAT-72)", () => {
  afterEach(() => sideChatPrefs.reset());

  it("opens a side chat by the device's choice and a fork in the main view", () => {
    expect(rowTarget({ kind: "side" }, undefined, true)).toBe("panel");
    expect(rowTarget({ kind: "fork" }, undefined, true)).toBe("main");
    sideChatPrefs.set("main");
    expect(rowTarget({ kind: "side" }, undefined, true)).toBe("main");
    expect(rowTarget({ kind: "fork" }, undefined, true)).toBe("main");
  });

  it("opens either in the other place for the middle button, when there is one", () => {
    expect(rowTarget({ kind: "side" }, { button: 1 }, true)).toBe("main");
    expect(rowTarget({ kind: "fork" }, { button: 1 }, true)).toBe("panel");
    expect(rowTarget({ kind: "fork" }, { button: 1 }, false)).toBe("main");
  });
});
