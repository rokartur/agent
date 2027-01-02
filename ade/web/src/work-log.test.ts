import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { Call } from "./thread";
import { picturesOf, WorkGroup } from "./work-log";

const read = (id: string, file: string, extra: Partial<Call> = {}): Call => ({
  id,
  title: `Read ${file}`,
  kind: "read",
  status: "completed",
  input: { file_path: file },
  content: [],
  output: null,
  ...extra,
});

test("a group shows each picture its calls read once, and the ones they answered with", () => {
  const block = { type: "content", content: { type: "image", mimeType: "image/png", data: "AA==" } };
  const calls = [
    read("a", "/repo/shot.png"),
    read("b", "/repo/shot.png"),
    read("c", "/repo/main.ts"),
    read("d", "/repo/gone.png", { status: "failed" }),
    read("e", "/repo/page.png", { content: [block] }),
  ];
  expect(picturesOf(calls, "/repo")).toEqual([
    { key: "/repo/shot.png", path: "shot.png" },
    { key: "e:0", src: "data:image/png;base64,AA==" },
  ]);
});

test("the open row of a running command shows the one line it has printed so far", () => {
  vi.stubGlobal("window", { innerHeight: 900 });
  const server: Call = {
    id: "dev",
    title: "bun run dev",
    kind: "execute",
    status: "in_progress",
    input: { command: "bun run dev" },
    content: [{ type: "content", content: { type: "text", text: "http://localhost:5173\n" } }],
    output: null,
  };
  const markup = renderToStaticMarkup(
    createElement(WorkGroup, {
      row: { id: 1, kind: "tools", calls: [server] },
      session: "s",
      live: false,
      open: true,
      onToggle: () => {},
      isPartOpen: () => false,
      onTogglePart: () => {},
      inlineDiffs: false,
      markdown: { wordWrap: true, math: false },
    }),
  );
  expect(markup).toContain("http://localhost:5173");
});

test("a running thought opens before its first words come, and an empty one of the past shows nothing", () => {
  const markup = (text: string, live: boolean, open: boolean) =>
    renderToStaticMarkup(
      createElement(WorkGroup, {
        row: { id: 1, kind: "thought", text },
        session: "s",
        live,
        open,
        onToggle: () => {},
        isPartOpen: () => false,
        onTogglePart: () => {},
        inlineDiffs: false,
        markdown: { wordWrap: true, math: false },
      }),
    );
  expect(markup("", true, false)).toContain('aria-expanded="false"');
  expect(markup("", true, true)).toContain("No thoughts yet.");
  expect(markup("Count the primes", true, true)).toContain("Count the primes");
  expect(markup("Count the primes", true, true)).not.toContain("No thoughts yet.");
  expect(markup("", false, false)).toBe("");
});
