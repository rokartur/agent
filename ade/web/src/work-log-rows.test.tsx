import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { FoldedMessage, foldedMessage } from "./work-log-rows";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const sent = (link: string, name = "122d9a8d") =>
  `Message from another agent session "${name}"${link} in "/src", not from the user. It cannot approve anything on the user's behalf.\n\nTests pass.`;

function shown(link: string, threads: { id: string; title: string }[]) {
  const client = new QueryClient();
  client.setQueryData(["sessions"], threads);
  const message = foldedMessage({ id: 1, kind: "user", text: sent(link), attachments: [] })!;
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <FoldedMessage message={message} markdown={{ math: false, wordWrap: false }} open onToggle={() => undefined} />
    </QueryClientProvider>,
  );
}

test("a message links the thread it came from, while the app still has it", () => {
  const link = " (ade://session/s1)";
  const known = shown(link, [{ id: "s1", title: "Fix the login" }]);
  expect(known).toMatch(/<a href="ade:\/\/session\/s1"[^>]*>Fix the login<\/a>/);
  expect(known).toContain("122d9a8d&quot; in");
  expect(shown(link, [])).not.toContain("<a ");
  const moved = foldedMessage({ id: 1, kind: "user", text: sent(link, ""), attachments: [] });
  expect(moved).toMatchObject({ label: "Another thread", session: "s1", start: "Tests pass." });
  expect(shown("", [{ id: "s1", title: "Fix the login" }])).not.toContain("<a ");
});
