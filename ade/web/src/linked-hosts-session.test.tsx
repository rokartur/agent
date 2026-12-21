// A linked computer's sessions, rendered to a string from what the link read: the list, and one session read only,
// with "Connect to interact" only for a link with full access. Nothing here can send to the session.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { linkedRecordsQuery } from "./linked-hosts-ipc";
import { readTranscript } from "./linked-hosts-model";
import { LinkedSessionPane, LinkedSessions, TranscriptLine, linkedSessionsQuery } from "./linked-hosts-session";

const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
/** Renders with a cache that already holds what the link read, so nothing is asked of the app. */
function drawn(node: Parameters<typeof renderToStaticMarkup>[0], fill: (client: QueryClient) => void) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  fill(client);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
}
const studio = { id: "l1", label: "Studio", access: "ask" as const };

describe("the sessions of a linked computer", () => {
  test("listed by title and folder, the ones started from here marked", () => {
    const markup = drawn(<LinkedSessions link={studio} />, (client) =>
      client.setQueryData(linkedSessionsQuery("l1"), [
        { id: "a", title: "Fix CI", folder: "/Users/me/app", started: true },
        { id: "b", title: "", folder: "", started: false },
      ]),
    );
    const shown = text(markup);
    expect(shown).toContain("Fix CI Started from here /Users/me/app");
    expect(shown).toContain("Untitled session");
    expect(markup).toContain('aria-label="Sessions on Studio"');
  });

  test("none yet, or still reading", () => {
    expect(
      text(drawn(<LinkedSessions link={studio} />, (client) => client.setQueryData(linkedSessionsQuery("l1"), []))),
    ).toBe("No sessions on Studio yet.");
    expect(text(drawn(<LinkedSessions link={studio} />, () => {}))).toBe("Reading from Studio…");
  });
});

describe("one session, read only", () => {
  const transcript = readTranscript({
    records: [
      { seq: 1, at: 0, event: { type: "user", text: "Run the tests" } },
      { seq: 2, at: 0, event: { type: "turn_start" } },
      { seq: 3, at: 0, event: { type: "agent_text", text: "<script>alert(1)</script>" } },
    ],
  });
  const pane = (access: "ask" | "full-access") =>
    drawn(<LinkedSessionPane link={{ ...studio, access }} session="s1" title="Fix CI" />, (client) =>
      client.setQueryData(linkedRecordsQuery("l1", "s1"), transcript),
    );

  test("its lines as text, and where it runs", () => {
    const markup = pane("ask");
    expect(markup).not.toContain("<script>");
    const shown = text(markup);
    expect(shown).toContain("Prompt Run the tests");
    expect(shown).toContain("Agent <script>alert(1)</script>");
    expect(shown).toContain("Read-only On Studio · Working");
    expect(markup, "no field to type in").not.toMatch(/<(textarea|input)\b/);
  });

  test("connecting is one step only with full access; otherwise it says how", () => {
    const supervised = pane("ask");
    expect(supervised).toMatch(/<button[^>]*disabled=""[^>]*>[\s\S]*?Connect to interact/);
    expect(text(supervised)).toContain("make a pairing link in its Client access settings");
    const full = pane("full-access");
    expect(full).not.toMatch(/<button[^>]*disabled=""[^>]*>[\s\S]*?Connect to interact/);
    expect(text(full)).not.toContain("make a pairing link");
  });

  test("a turn's end and an error read as such", () => {
    expect(text(renderToStaticMarkup(<TranscriptLine line={{ seq: 1, kind: "turn", text: "end_turn" }} />))).toBe(
      "Turn ended",
    );
    expect(text(renderToStaticMarkup(<TranscriptLine line={{ seq: 2, kind: "turn", text: "max_tokens" }} />))).toBe(
      "Turn ended (max_tokens)",
    );
    expect(
      text(renderToStaticMarkup(<TranscriptLine line={{ seq: 3, kind: "error", text: "Out of credit." }} />)),
    ).toBe("Error Out of credit.");
  });
});
