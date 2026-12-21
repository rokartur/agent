// The composer's presentational parts rendered to a string: the names a screen reader and the e2e suite find, which
// are the ones T3 Code 0.1.18 uses (CHAT-06, CHAT-09, CHAT-11, CHAT-16 to CHAT-19, CHAT-27).
import { PromptInput } from "@rokartur/ui/prompt-input";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { PrimaryAction } from "./composer-actions.tsx";
import { ChipsRow, MentionChip, PromptText } from "./composer-chips.tsx";
import { CitationsRow } from "./composer-citation-chips.tsx";
import { citationKey, type QuoteSource } from "./composer-citations";
import { CollapsedComposer } from "./composer-collapsed.tsx";
import { nextChoice } from "./composer-controls.tsx";
import { ComposerHighlight } from "./composer-highlight.tsx";
import { menuRowHeight, nextEnabled } from "./composer-menu.tsx";
import { emptyQueue, type QueueState } from "./composer-queue";
import { QueueList } from "./composer-queue-list.tsx";
import type { PrimaryKind } from "./composer-send";
import type { StashEntry } from "./composer-stash";
import { StashBadge, StashList } from "./composer-stash-drawer.tsx";

const noop = () => {};

/** The buttons of a rendered string, in order: their name, and what the tests ask of them. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => {
    const attributes = found[1] ?? "";
    return {
      label: /aria-label="([^"]*)"/.exec(attributes)?.[1] ?? (found[2] ?? "").replace(/<[^>]+>/g, ""),
      type: /\stype="([^"]*)"/.exec(attributes)?.[1],
      disabled: /\sdisabled=""/.test(attributes),
      attributes,
    };
  });
}
const labels = (markup: string) => buttons(markup).map((button) => button.label);
const text = (markup: string) => markup.replace(/<[^>]+>/g, "");

describe("the queue over the composer (CHAT-18, CHAT-19)", () => {
  const entry = (id: string, message: string, over: { files?: string[]; error?: string } = {}) => ({
    id,
    text: message,
    files: over.files ?? [],
    ...(over.error === undefined ? {} : { error: over.error }),
  });
  const queue = (over: Partial<QueueState<string>>): QueueState<string> => ({ ...emptyQueue<string>(), ...over });
  const draw = (state: QueueState<string>, shortcut?: string) =>
    renderToStaticMarkup(
      <QueueList
        state={state}
        sendNowTitle={() => "Start a turn with this message"}
        shortcut={shortcut}
        onSendNow={noop}
        onEdit={noop}
        onCancelEdit={noop}
        onRemove={noop}
        onMove={noop}
        onResume={noop}
      />,
    );

  test("nothing waits: nothing is drawn", () => {
    expect(draw(emptyQueue<string>())).toBe("");
  });

  test("the region, the list and each row are named, and a row has its actions", () => {
    const html = draw(queue({ entries: [entry("a", "first"), entry("b", "second")] }));
    expect(html).toContain('aria-label="2 queued messages"');
    expect(html).toContain('aria-label="Queued messages"');
    expect(html).toContain('aria-label="Queued message 1 of 2, not sent"');
    expect(html).toContain('aria-label="Queued message 2 of 2, not sent"');
    expect(text(html)).toContain("2 queued");
    expect(labels(html)).toEqual([
      "Move queued message up",
      "Move queued message down",
      "Send now",
      "Edit queued message",
      "Remove from queue",
      "Move queued message up",
      "Move queued message down",
      "Send now",
      "Edit queued message",
      "Remove from queue",
    ]);
    // The first cannot go up, the last cannot go down.
    expect(buttons(html).map((button) => button.disabled)).toEqual([
      true,
      false,
      false,
      false,
      false,
      false,
      true,
      false,
      false,
      false,
    ]);
    // No button of the queue says Stop: `title` is a description, the name is the label.
    expect(html).toContain('title="Start a turn with this message"');
    expect(labels(html).some((label) => /stop/i.test(label))).toBe(false);
  });

  test("one message has nothing to move past, and the oldest shows the key that sends it", () => {
    const html = draw(queue({ entries: [entry("a", "only")] }), "ctrl+enter");
    expect(labels(html)).toEqual(["Send now", "Edit queued message", "Remove from queue"]);
    expect(html).toContain("<kbd");
  });

  test("a held queue says so and has Resume", () => {
    const html = draw(queue({ entries: [entry("a", "first")], paused: true }));
    expect(html).toContain('data-paused=""');
    expect(text(html)).toContain("Paused");
    expect(labels(html)).toContain("Resume");
    expect(draw(queue({ entries: [entry("a", "first")] }))).not.toContain("Paused");
  });

  test("the message open in the composer says so and can only be cancelled", () => {
    const html = draw(
      queue({
        entries: [entry("a", "first"), entry("b", "second")],
        editing: { id: "a", held: { text: "", files: [] } },
      }),
    );
    expect(text(html)).toContain("Editing in the composer");
    expect(labels(html).slice(0, 1)).toEqual(["Cancel editing queued message"]);
    // Another message cannot be opened while one is.
    const edit = buttons(html).filter((button) => button.label === "Edit queued message");
    expect(edit.map((button) => button.disabled)).toEqual([true]);
  });

  test("a message that could not be sent shows why, and its attachments are counted", () => {
    const html = draw(
      queue({ entries: [entry("a", "first", { error: "The agent is not running.", files: ["one", "two"] })] }),
    );
    expect(html).toContain('data-failed=""');
    expect(html).toMatch(/role="alert"[^>]*>The agent is not running\./);
    expect(text(html)).toContain("2 attachments");
  });

  test("a queue of more than three shows its first two and a button for the rest", () => {
    const entries = ["a", "b", "c", "d"].map((id) => entry(id, `message ${id}`));
    const html = draw(queue({ entries }));
    expect(html.match(/aria-label="Queued message \d of 4, not sent"/g)).toHaveLength(2);
    const fold = buttons(html).at(-1)!;
    expect(fold.label).toBe("Show all 4 queued");
    expect(fold.attributes).toContain('aria-expanded="false"');
    // Three fit without a fold.
    expect(labels(draw(queue({ entries: entries.slice(0, 3) })))).not.toContain("Show all 3 queued");
  });

  test("the fold stays open over the message being edited", () => {
    const entries = ["a", "b", "c", "d"].map((id) => entry(id, `message ${id}`));
    const html = draw(queue({ entries, editing: { id: "d", held: { text: "draft", files: [] } } }));
    expect(html.match(/aria-label="Queued message \d of 4, not sent"/g)).toHaveLength(4);
    const fold = buttons(html).at(-1)!;
    expect(fold.label).toBe("Show fewer");
    expect(fold.disabled).toBe(true);
  });
});

describe("the stash (CHAT-09)", () => {
  const stashed = (id: string, over: Partial<StashEntry> = {}): StashEntry => ({
    id,
    text: `draft ${id}`,
    files: [],
    session: "s-1",
    at: Date.UTC(2026, 11, 20, 12, 0, 0),
    ...over,
  });
  const draw = (entries: StashEntry[], over: { highlighted?: string; lost?: boolean; shortcut?: string } = {}) =>
    renderToStaticMarkup(
      <StashList
        entries={entries}
        highlighted={over.highlighted ?? null}
        session="s-1"
        lost={() => over.lost ?? false}
        shortcut={over.shortcut}
        now={Date.UTC(2026, 11, 20, 12, 5, 0)}
        onHighlight={noop}
        onRestore={noop}
        onDelete={noop}
        onClose={noop}
      />,
    );

  test("without a stashed draft there is no tab", () => {
    expect(renderToStaticMarkup(<StashBadge count={0} open={false} onToggle={noop} />)).toBe("");
  });

  test("the tab says how many drafts wait and whether the drawer is open", () => {
    const html = renderToStaticMarkup(<StashBadge count={2} open={false} onToggle={noop} />);
    expect(labels(html)).toEqual(["Stashed prompts: 2. Open stash."]);
    expect(html).toContain('data-prompt-stash-badge=""');
    expect(html).toContain('aria-expanded="false"');
    expect(text(html)).toBe("Stash2");
    expect(renderToStaticMarkup(<StashBadge count={2} open onToggle={noop} />)).toContain('aria-expanded="true"');
  });

  test("the drawer names what restores and what deletes each draft", () => {
    const html = draw([stashed("a"), stashed("b", { text: "second\n  draft" })], { highlighted: "b" });
    expect(html).toContain('aria-label="Stashed prompts"');
    expect(labels(html)).toEqual([
      "Close stash",
      "Restore stashed prompt: draft a",
      "Delete stashed prompt",
      "Restore stashed prompt: second draft",
      "Delete stashed prompt",
    ]);
    expect(html.match(/data-highlighted=""/g)).toHaveLength(1);
    expect(html).toMatch(/data-stash-entry="b" data-highlighted=""/);
    expect(html).toContain('data-stash-restore="a"');
    // Every button is a button, not a submit: the drawer is drawn outside the form.
    expect(buttons(html).every((button) => button.type === "button")).toBe(true);
  });

  test("a draft says what it carries: attachments, lost ones, another session", () => {
    const withFile = stashed("a", { files: [{ name: "notes.md", size: 12, type: "text/markdown" }] });
    expect(text(draw([withFile]))).toContain("1");
    expect(draw([withFile])).toContain('title="1 attachment"');
    expect(text(draw([withFile], { lost: true }))).toContain("1 attachment unavailable");
    expect(text(draw([stashed("b", { session: "s-2" })]))).toContain("Another session");
    expect(text(draw([stashed("c")]))).not.toContain("Another session");
  });

  test("an empty drawer says how to stash", () => {
    const html = draw([], { shortcut: "mod+s" });
    expect(text(html)).toContain("Nothing stashed yet.");
    expect(text(html)).toContain("with a prompt in the composer to stash it.");
    expect(labels(html)).toEqual(["Close stash"]);
  });
});

describe("mentions as chips (CHAT-27, CHAT-29)", () => {
  const known = {
    files: new Set(["src/main.rs", "docs/my notes.md"]),
    skills: new Set(["review"]),
    sessions: new Map([["s-2", "Release notes"]]),
  };

  test("a chip names what it opens and what it removes", () => {
    const html = renderToStaticMarkup(
      <MentionChip
        chip={{ kind: "file", label: "main.rs", value: "src/main.rs", title: "src/main.rs" }}
        onOpen={noop}
        onRemove={noop}
      />,
    );
    expect(html).toContain('data-chip="file"');
    expect(html).toContain('title="src/main.rs"');
    expect(labels(html)).toEqual(["Open file main.rs", "Remove file main.rs"]);
  });

  test("without a way to open it, and for a session the window cannot find, a chip is not a button", () => {
    const plain = renderToStaticMarkup(<MentionChip chip={{ kind: "skill", label: "review", value: "review" }} />);
    expect(buttons(plain)).toEqual([]);
    const missing = renderToStaticMarkup(
      <MentionChip chip={{ kind: "thread", label: "s-9", value: "s-9", unavailable: true }} onOpen={noop} />,
    );
    expect(buttons(missing)).toEqual([]);
    expect(missing).toContain('data-unavailable=""');
    expect(missing).toContain('title="This session is not in this window"');
  });

  test("the row over the field lists each mention once, in the order it is written", () => {
    const html = renderToStaticMarkup(
      <ChipsRow
        text="Read @src/main.rs with $review, then @src/main.rs again and @thread:s-2"
        known={known}
        onRemove={noop}
      />,
    );
    expect(html).toContain('aria-label="Mentions"');
    expect(labels(html)).toEqual(["Remove file main.rs", "Remove skill review", "Remove session Release notes"]);
  });

  test("a draft with no mention, or one over the limit, has no row", () => {
    expect(renderToStaticMarkup(<ChipsRow text="mail @alice about $HOME" known={known} />)).toBe("");
    const long = `@src/main.rs ${"x".repeat(20_001)}`;
    expect(renderToStaticMarkup(<ChipsRow text={long} known={known} />)).toBe("");
  });

  test("a sent prompt keeps its words, draws its mentions as chips, and never draws code as one", () => {
    const html = renderToStaticMarkup(
      <PromptText text="Read @src/main.rs and `@src/main.rs` in @thread:s-2" sessions={known.sessions} known={known} />,
    );
    expect(html.match(/data-chip="file"/g)).toHaveLength(1);
    expect(html.match(/data-chip="thread"/g)).toHaveLength(1);
    expect(text(html)).toBe("Read main.rs and `@src/main.rs` in Release notes");
    // Inert without `onOpen`: no button is drawn.
    expect(buttons(html)).toEqual([]);
  });
});

describe("quotes as chips (CHAT-65)", () => {
  const sources = new Map<string, QuoteSource>([
    [citationKey("> one\n> two"), { session: "s", row: 7, turns: 2 }],
    [citationKey("> How it starts"), { session: "s", row: 9, turns: 3, reply: true }],
  ]);
  const sourceOf = (markdown: string) => sources.get(citationKey(markdown)) ?? null;
  const draw = (draft: string, canOpen = true) =>
    renderToStaticMarkup(
      <CitationsRow
        text={draft}
        sourceOf={sourceOf}
        canOpen={() => canOpen}
        onOpen={noop}
        onComment={noop}
        onRemove={noop}
      />,
    );

  test("a draft with no quote the window knows has no row", () => {
    expect(draw("> typed by hand\n\nand a comment")).toBe("");
    expect(draw("no quote at all")).toBe("");
  });

  test("a quote is a chip that leads to its source, takes a comment and can be taken out", () => {
    const html = draw("> one\n> two\n\n");
    expect(html).toContain('aria-label="Quotes"');
    expect(html).toContain('data-chip="citation"');
    expect(html).not.toContain("data-reply");
    expect(text(html)).toBe("one two");
    expect(labels(html)).toEqual([
      "View cited assistant text: one two",
      "Add comment to citation: one two",
      "Remove citation: one two",
    ]);
  });

  test("with something typed under the quote the pencil edits that comment", () => {
    expect(labels(draw("> one\n> two\n\nwhy two?"))).toContain("Edit citation comment: one two");
  });

  test("a reply's quote says what the message replies to, and is cancelled, not commented", () => {
    const html = draw("> How it starts\n\nmy answer");
    expect(html).toContain('data-reply=""');
    expect(text(html)).toBe("Replying toHow it starts");
    expect(labels(html)).toEqual(["Go to the response this replies to: How it starts", "Cancel reply"]);
  });

  test("a quote whose source cannot be shown is no button, and still leaves the draft", () => {
    expect(labels(draw("> one\n> two\n\n", false))).toEqual([
      "Add comment to citation: one two",
      "Remove citation: one two",
    ]);
  });

  test("the chips are in the order the quotes are written", () => {
    const html = draw("> one\n> two\n\nfirst\n\n> How it starts\n\n");
    expect(html.match(/data-chip="citation"/g)).toHaveLength(2);
    expect(html.indexOf("one two")).toBeLessThan(html.indexOf("How it starts"));
  });
});

describe("the composer folded to one row (CHAT-06)", () => {
  test("an empty one shows what the field would, and the button that opens it", () => {
    const html = renderToStaticMarkup(
      <CollapsedComposer text="  " placeholder="Ask Agent…" known={{}} action={<i data-action="" />} onExpand={noop} />,
    );
    expect(html).toContain('data-slot="composer-collapsed"');
    expect(labels(html)).toEqual(["Expand composer"]);
    expect(buttons(html)[0]!.attributes).toContain('data-empty=""');
    expect(text(html)).toBe("Ask Agent…");
    // The round button is beside the row's button, not inside it.
    expect(html).toMatch(/<\/button><i data-action=""><\/i>/);
  });

  test("a draft is shown with its mentions as chips that are not buttons", () => {
    const html = renderToStaticMarkup(
      <CollapsedComposer
        text="Read @src/main.rs first"
        placeholder="Ask Agent…"
        known={{ files: new Set(["src/main.rs"]) }}
        action={null}
        onExpand={noop}
      />,
    );
    expect(buttons(html)).toHaveLength(1);
    expect(buttons(html)[0]!.attributes).not.toContain('data-empty=""');
    expect(html).toContain('data-chip="file"');
    expect(text(html)).toBe("Read main.rs first");
  });
});

describe("the round button (CHAT-16, CHAT-17, CHAT-19)", () => {
  const draw = (kind: PrimaryKind, label: string, working: boolean) =>
    renderToStaticMarkup(
      <PromptInput onSubmit={noop} status="ready">
        <PrimaryAction
          action={{ kind, label }}
          working={working}
          onSend={noop}
          onStop={noop}
          onResume={noop}
          onUpdate={noop}
          onRetry={noop}
        />
      </PromptInput>,
    );

  test("Send submits the form and is marked as unavailable while there is nothing to send", () => {
    const [send, ...rest] = buttons(draw("send", "Send message", false));
    expect(rest).toEqual([]);
    expect(send).toMatchObject({ label: "Send message", type: "submit", disabled: false });
    expect(send!.attributes).toContain('data-mode="send"');
    expect(send!.attributes).toContain('aria-disabled="true"');
  });

  test("during a turn a message to send has Stop beside it, and only that button is named Stop", () => {
    const found = buttons(draw("steer", "Steer message", true));
    expect(found.map((button) => [button.label, button.type])).toEqual([
      ["Stop", "button"],
      ["Steer message", "submit"],
    ]);
    expect(found[0]!.attributes).toContain('data-composer-stop=""');
    expect(found[1]!.attributes).toContain('data-mode="steer"');
    expect(buttons(draw("queue", "Queue message", true)).map((button) => button.label)).toEqual([
      "Stop",
      "Queue message",
    ]);
  });

  test("with nothing to send the round button is Stop itself", () => {
    const found = buttons(draw("stop", "Stop", true));
    expect(found.map((button) => [button.label, button.type])).toEqual([["Stop", "button"]]);
    expect(found[0]!.attributes).toContain('data-mode="stop"');
  });

  test("Resume and Update are buttons of their own, never a submit", () => {
    expect(buttons(draw("resume", "Resume thread", false)).map((button) => [button.label, button.type])).toEqual([
      ["Resume thread", "button"],
    ]);
    expect(
      buttons(draw("update", "Update queued message", false)).map((button) => [button.label, button.type]),
    ).toEqual([["Update queued message", "button"]]);
  });

  test("a command runs through the form, and the buttons for a missing agent stay as they were", () => {
    expect(buttons(draw("run", "Run command", false)).map((button) => [button.label, button.type])).toEqual([
      ["Run command", "submit"],
    ]);
    const cloning = buttons(draw("unavailable", "Cloning the project", false));
    expect(cloning).toMatchObject([{ label: "Cloning the project", type: "button", disabled: true }]);
    expect(buttons(draw("retry", "Retry connecting to Agent CLI", false))).toMatchObject([
      { label: "Retry connecting to Agent CLI", type: "button", disabled: false },
    ]);
  });
});

describe("the field's Markdown layer and the menus (CHAT-02, CHAT-10, CHAT-11)", () => {
  test("the layer draws every character of the draft, styled where it is Markdown", () => {
    const draft = "Fix **this** with `cargo test` and @src/main.rs";
    const html = renderToStaticMarkup(<ComposerHighlight text={draft} known={{ files: new Set(["src/main.rs"]) }} />);
    expect(text(html)).toBe(draft);
    expect(html).toContain('data-md="strong"');
    expect(html).toContain('data-md="code"');
    expect(html).toContain('<span data-md="file">@src/main.rs</span>');
  });

  test("a menu row is 28 px high, and 32 px in a narrow view, as T3 Code's", () => {
    expect(menuRowHeight(false)).toBe(28);
    expect(menuRowHeight(true)).toBe(32);
  });

  test("the arrows go around the ends and pass rows that cannot be picked", () => {
    const rows = [{}, { disabled: true }, {}];
    expect(nextEnabled(rows, 0, 1)).toBe(2);
    expect(nextEnabled(rows, 2, 1)).toBe(0);
    expect(nextEnabled(rows, 0, -1)).toBe(2);
    expect(nextEnabled([{ disabled: true }], 0, 1)).toBe(0);
  });

  test("a picker's key steps to the next choice, around the end", () => {
    const choices = ["fast", "smart"].map((value) => ({ value, name: value, description: "" }));
    expect(nextChoice({ choices, current: "fast" })?.value).toBe("smart");
    expect(nextChoice({ choices, current: "smart" })?.value).toBe("fast");
    expect(nextChoice({ choices: choices.slice(0, 1), current: "fast" })).toBeNull();
  });
});
