// The head of a side chat's thread, rendered to a string: the link back to its source and the actions T3 Code's
// `SideThreadPane` offers, each only where it applies (CHAT-70, CHAT-71).
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Related } from "./side-chat-bindings";
import { ContextLink, SideChatHead, type SideChatHeadProps } from "./side-chat-pane";

const noop = () => {};
const html = (node: ReactNode) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#x27;/g, "'")
    .replace(/\s+/g, " ")
    .trim();
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);

const source = (over: Partial<Related> = {}): Related => ({
  id: "s",
  title: "Plan the cut",
  kind: "side",
  archived: false,
  used: true,
  prompted: true,
  missing: false,
  ...over,
});

const head = (over: Partial<SideChatHeadProps> = {}) =>
  html(
    <SideChatHead
      title="Side chat"
      context={source()}
      addToChatReason=""
      inPanel
      onOpenContext={noop}
      onAddToChat={noop}
      onOpenInMain={noop}
      onDelete={noop}
      onClose={noop}
      {...over}
    />,
  );

describe("the link back to the source (CHAT-71)", () => {
  it("names the session a side chat's context came from, and the one a fork was made from", () => {
    expect(text(html(<ContextLink context={source()} onOpen={noop} />))).toBe("Context from Plan the cut");
    expect(text(html(<ContextLink context={source({ kind: "fork" })} onOpen={noop} />))).toBe(
      "Forked from Plan the cut",
    );
    expect(text(html(<ContextLink context={source({ title: " " })} onOpen={noop} />))).toBe("Context from Untitled");
  });

  it("is a button while the source exists, and only its name once it was deleted", () => {
    expect(html(<ContextLink context={source()} onOpen={noop} />)).toMatch(/^<button type="button"/);
    const gone = html(<ContextLink context={source({ id: "gone", title: "", missing: true })} onOpen={noop} />);
    expect(gone).toMatch(/^<span/);
    expect(text(gone)).toBe("Context from Deleted session");
  });
});

describe("the head of a side chat (CHAT-70, CHAT-71)", () => {
  it("offers every action beside its source", () => {
    const markup = head();
    expect(text(markup)).toMatch(/^Side chat Context from Plan the cut\b/);
    // What Add to chat does is said beside it.
    expect(text(markup)).toContain("Adds this side chat to the main thread's next message.");
    expect(labels(markup)).toEqual([
      "Side chat",
      "Add to chat",
      "Open in main view",
      "Delete side chat",
      "Close side chat",
    ]);
    expect(markup).not.toContain('aria-disabled="true"');
  });

  it("keeps Add to chat in reach but not in use before the first message", () => {
    const markup = head({ addToChatReason: "Available after the first message." });
    expect(markup).toMatch(/aria-label="Add to chat" aria-disabled="true"/);
    expect(text(markup)).toContain("Available after the first message.");
    expect(text(markup)).not.toContain("Adds this side chat");
    // Never `disabled`: the reason is a tooltip, which a disabled button cannot show.
    expect(markup).not.toMatch(/ disabled=""/);
  });

  it("has no panel actions in the main view, and no Add to chat without a composer to write to", () => {
    expect(labels(head({ inPanel: false, onAddToChat: undefined }))).toEqual(["Side chat", "Delete side chat"]);
  });

  it("falls back to the name of the feature for a side chat without a title", () => {
    expect(text(head({ title: "  ", context: null, onAddToChat: undefined }))).toBe("Side chat");
  });
});
