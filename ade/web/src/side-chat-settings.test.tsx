// Settings → Chat's "Open subagents and side chats in" row, rendered to a string, with T3 Code's words (CHAT-72).
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { createSideChatPrefsStore } from "./side-chat-prefs";
import { OpenTargetRow, SideChatOpenTargetSetting } from "./side-chat-settings";

const noop = () => {};
const html = (node: ReactNode) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/\s+/g, " ")
    .trim();
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);

describe("where subagents and side chats open (CHAT-72)", () => {
  it("names the row and says what the other click does, in the platform's words", () => {
    const apple = html(<OpenTargetRow target="panel" onChange={noop} onReset={noop} apple />);
    expect(text(apple)).toContain("Open subagents and side chats in");
    expect(text(apple)).toContain("⌘-click or middle-click opens it in the main view instead.");
    const other = html(<OpenTargetRow target="main" onChange={noop} onReset={noop} apple={false} />);
    expect(text(other)).toContain("Ctrl-click or middle-click opens it in the side panel instead.");
  });

  it("shows the choice in a select with the row's name", () => {
    const markup = html(<OpenTargetRow target="main" onChange={noop} onReset={noop} apple />);
    expect(labels(markup)).toContain("Open subagents and side chats in");
    expect(text(markup)).toContain("Main view");
  });

  it("offers the reset only away from T3 Code's default, the side panel", () => {
    const reset = "Reset where subagents and side chats open to default";
    expect(labels(html(<OpenTargetRow target="panel" onChange={noop} onReset={noop} apple />))).not.toContain(reset);
    expect(labels(html(<OpenTargetRow target="main" onChange={noop} onReset={noop} apple />))).toContain(reset);
  });

  it("reads the device's choice from its store", () => {
    const stored = { value: '{"version":1,"sideThreadOpenTarget":"main"}' };
    const store = createSideChatPrefsStore({
      getItem: () => stored.value,
      setItem: (_, value) => void (stored.value = value),
    });
    expect(text(html(<SideChatOpenTargetSetting store={store} />))).toContain("opens it in the side panel instead.");
  });
});
