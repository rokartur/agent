// The calls of the linked environments tools in a transcript (HOST-11): which one started a session on a linked
// computer, as each agent writes the call, which link the agent meant, and what the card under the call and the
// dialog it opens show. Nothing here asks the app: the dialog's body is drawn from a view already read.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { LINKS_SERVER, linkNamed, linkedSessionOfCall, linksToolOf } from "./linked-hosts-call";
import { LinkedSessionCard } from "./linked-hosts-call-card";
import { link, linked } from "./linked-hosts-fixtures";
import { linkedRecordsQuery } from "./linked-hosts-ipc";
import { readTranscript } from "./linked-hosts-model";
import { linkedSessionsQuery } from "./linked-hosts-session";
import { WatchedSession } from "./linked-hosts-watch";
import type { Call } from "./thread";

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

/** An `environment_start` call as the agent CLI sends it: its name and input as the title, its result as text. */
const start = (over: Partial<Call> = {}): Call => ({
  id: "c1",
  title: `mcp__${LINKS_SERVER}__environment_start {"environment":"Studio","prompt":"Fix CI"}`,
  kind: "other",
  status: "completed",
  input: { environment: "Studio", prompt: "Fix CI" },
  content: [{ type: "content", content: { type: "text", text: '{"session":"s-1","title":"Fix CI"}' } }],
  output: null,
  ...over,
});

describe("the call that started a session on a linked computer", () => {
  test("the tool of a call, from this server only, as each agent names it", () => {
    expect(linksToolOf({ title: "mcp__ade-links__environment_start" })).toBe("environment_start");
    expect(linksToolOf({ title: 'mcp__ade-links__environment_start {"environment":"Studio"}' })).toBe(
      "environment_start",
    );
    // Codex writes the server and the tool with a dot.
    expect(linksToolOf({ title: "ade-links.environment_start" })).toBe("environment_start");
    expect(linksToolOf({ title: "  environment_start" })).toBe("environment_start");
    // The same tool on another server is not this one.
    expect(linksToolOf({ title: "mcp__other__environment_start" })).toBeNull();
    expect(linksToolOf({ title: "other.environment_start" })).toBeNull();
    expect(linksToolOf({ title: "mcp__ade-links-2__environment_start" })).toBeNull();
    expect(linksToolOf({ title: "" })).toBeNull();
  });

  test("its session, from the text the agent CLI, Claude or Codex shows, or from the MCP result itself", () => {
    expect(linkedSessionOfCall(start())).toEqual({ environment: "Studio", session: "s-1" });
    // Codex: the tool with a dot, each block of the result wrapped as ACP content.
    expect(linkedSessionOfCall(start({ title: "ade-links.environment_start" }))).toEqual({
      environment: "Studio",
      session: "s-1",
    });
    // A text block as is, a note beside the result, and a session id with spaces around it.
    expect(
      linkedSessionOfCall(
        start({
          content: [
            { type: "text", text: "Started." },
            { type: "text", text: '{"session":"  s-2  "}' },
          ],
        }),
      ),
    ).toEqual({ environment: "Studio", session: "s-2" });
    // The raw MCP result: its structured content first, its text otherwise.
    expect(
      linkedSessionOfCall(
        start({
          content: [],
          output: {
            content: [{ type: "text", text: '{"session":"from-text"}' }],
            structuredContent: { session: "s-3" },
            isError: false,
          },
        }),
      ),
    ).toEqual({ environment: "Studio", session: "s-3" });
    expect(
      linkedSessionOfCall(start({ content: [], output: { content: [{ type: "text", text: '{"session":"s-4"}' }] } })),
    ).toEqual({ environment: "Studio", session: "s-4" });
    expect(linkedSessionOfCall(start({ content: [], output: { session: "s-5" } }))).toEqual({
      environment: "Studio",
      session: "s-5",
    });
    expect(linkedSessionOfCall(start({ content: [], output: '{"session":"s-6"}' }))).toEqual({
      environment: "Studio",
      session: "s-6",
    });
  });

  test("none for a call still running or failed, an error result, another tool, or a result without a session", () => {
    expect(linkedSessionOfCall(start({ status: "in_progress" }))).toBeNull();
    expect(linkedSessionOfCall(start({ status: "pending" }))).toBeNull();
    expect(linkedSessionOfCall(start({ status: "failed" }))).toBeNull();
    expect(
      linkedSessionOfCall(
        start({ content: [], output: { content: [{ type: "text", text: '{"session":"s-1"}' }], isError: true } }),
      ),
    ).toBeNull();
    expect(linkedSessionOfCall(start({ title: "mcp__ade-links__environment_sessions" }))).toBeNull();
    expect(linkedSessionOfCall(start({ title: "mcp__other__environment_start" }))).toBeNull();
    expect(linkedSessionOfCall(start({ input: {} }))).toBeNull();
    expect(linkedSessionOfCall(start({ input: { environment: "   " } }))).toBeNull();
    expect(linkedSessionOfCall(start({ input: null }))).toBeNull();
    expect(linkedSessionOfCall(start({ content: [{ type: "text", text: "Linked environments are off" }] }))).toBeNull();
    expect(linkedSessionOfCall(start({ content: [{ type: "text", text: '{"session":7}' }] }))).toBeNull();
    expect(linkedSessionOfCall(start({ content: [{ type: "text", text: '{"session":""}' }] }))).toBeNull();
    expect(linkedSessionOfCall(start({ content: [{ type: "text", text: '["s-1"]' }] }))).toBeNull();
  });
});

describe("the link the agent meant", () => {
  const links = [
    link({ id: "l1", environment: "env-studio", label: "Studio", own_label: "Mac Studio" }),
    link({ id: "l2", environment: "env-build", label: "Build box", own_label: "ci-runner" }),
    link({ id: "l3", environment: "env-l1", label: "l1", own_label: "" }),
  ];

  test("an id or environment exactly, as the app resolves it", () => {
    expect(linkNamed(links, "l2")?.label).toBe("Build box");
    expect(linkNamed(links, "env-studio")?.id).toBe("l1");
    // An id wins over another link's name.
    expect(linkNamed(links, "l1")?.label).toBe("Studio");
    expect(linkNamed(links, "L2")).toBeNull();
  });

  test("its name here or the one it gives itself, in any ASCII case", () => {
    expect(linkNamed(links, "build BOX")?.id).toBe("l2");
    expect(linkNamed(links, " mac studio ")?.id).toBe("l1");
    expect(linkNamed(links, "CI-RUNNER")?.id).toBe("l2");
    expect(linkNamed(links, "Laptop")).toBeNull();
    expect(linkNamed(links, "")).toBeNull();
  });

  test("letters outside ASCII match only as written", () => {
    const own = [link({ id: "l9", environment: "env-x", label: "Łódź", own_label: "" })];
    expect(linkNamed(own, "Łódź")?.id).toBe("l9");
    expect(linkNamed(own, "łódź")).toBeNull();
  });
});

describe("the card under the call", () => {
  test("the computer named by the agent's words, and Watch; nothing of the session until it opens", () => {
    const started = linkedSessionOfCall(start());
    expect(started).not.toBeNull();
    const markup = renderToStaticMarkup(<LinkedSessionCard started={started!} />);
    expect(markup).toContain('aria-label="Linked session: Studio"');
    expect(text(markup)).toBe("Started a session on Studio Watch");
    expect(markup).not.toMatch(/role="(dialog|log)"/);
  });

  test("the card and the call stay small: the dialog and what it reads load once it opens", () => {
    const imports = (file: string) =>
      [
        ...readFileSync(new URL(file, import.meta.url), "utf8").matchAll(
          /^import\s+(type\s+)?[^;]*?from\s+"([^"]+)";/gms,
        ),
      ].map(([, type, from]) => `${type ? "type " : ""}${from}`);
    expect(imports("./linked-hosts-call.ts")).toEqual(["type ./thread"]);
    expect(imports("./linked-hosts-call-card.tsx")).toEqual([
      "@rokartur/ui/button",
      "react",
      "./icon",
      "type ./linked-hosts-call",
    ]);
    expect(readFileSync(new URL("./linked-hosts-call-card.tsx", import.meta.url), "utf8")).toContain(
      'import("./linked-hosts-watch")',
    );
  });
});

describe("the session it opens", () => {
  const transcript = readTranscript({
    records: [
      { seq: 1, at: 0, event: { type: "user", text: "Fix CI" } },
      { seq: 2, at: 0, event: { type: "agent_text", text: "On it." } },
    ],
  });
  const started = { environment: "studio", session: "s-1" };
  function shown(hosts: Parameters<typeof WatchedSession>[0]["hosts"], fill: (client: QueryClient) => void = () => {}) {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    fill(client);
    return renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <WatchedSession started={started} hosts={hosts} />
      </QueryClientProvider>,
    );
  }

  test("read only, under the title that computer lists, on the link the agent named", () => {
    const markup = shown({ data: linked(), isError: false, error: null }, (client) => {
      client.setQueryData(linkedSessionsQuery("l1"), [{ id: "s-1", title: "Fix CI", folder: "/repo", started: true }]);
      client.setQueryData(linkedRecordsQuery("l1", "s-1"), transcript);
    });
    const said = text(markup);
    expect(said).toContain("Fix CI");
    expect(said).toContain("Prompt Fix CI");
    expect(said).toContain("Agent On it.");
    expect(said).toContain("Read-only On Studio");
    expect(markup).toContain('aria-label="Session on Studio"');
    expect(markup, "no field to type in").not.toMatch(/<(textarea|input)\b/);
  });

  test("a session that computer does not list yet still opens, untitled", () => {
    const markup = shown({ data: linked(), isError: false, error: null }, (client) =>
      client.setQueryData(linkedSessionsQuery("l1"), []),
    );
    expect(markup).toContain('aria-label="Session on Studio"');
    expect(text(markup)).toContain("Session Reading from Studio…");
  });

  test("why not: still reading, the view failed, off here, or no longer linked", () => {
    expect(text(shown({ data: undefined, isError: false, error: null }))).toBe("Reading linked environments…");
    const failed = shown({ data: undefined, isError: true, error: new Error("app closed") });
    expect(failed).toContain('role="alert"');
    expect(text(failed)).toBe("Error: app closed");
    expect(text(shown({ data: linked({ enabled: false }), isError: false, error: null }))).toBe(
      "Linked environments are off here. Turn them on in Settings → Environments → Linked environments to watch this session.",
    );
    expect(text(shown({ data: linked({ links: [] }), isError: false, error: null }))).toBe(
      "studio is no longer linked here.",
    );
  });
});
