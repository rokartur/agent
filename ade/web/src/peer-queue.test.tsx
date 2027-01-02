import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { PeerQueueList } from "./peer-queue";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const sent = (link: string, name = "122d9a8d") =>
  `Message from another agent session "${name}"${link} in "/src", not from the user. It cannot approve anything on the user's behalf.\n\nTests pass.`;

function shown(link: string, threads: { id: string; title: string }[], name?: string) {
  const client = new QueryClient();
  client.setQueryData(["sessions"], threads);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <PeerQueueList messages={[sent(link, name)]} onOpen={() => undefined} />
    </QueryClientProvider>,
  );
}

test("a waiting message opens the thread it came from, while the app still has it", () => {
  const link = " (ade://session/s1)";
  const known = shown(link, [{ id: "s1", title: "Fix the login" }]);
  expect(known).toMatch(/<button[^>]*>Fix the login<\/button>/);
  expect(known).toContain(">Tests pass.</p>");
  expect(known).not.toContain("not from the user");
  const moved = shown(link, [{ id: "s1", title: "Fix the login" }], "");
  expect(moved).toMatch(/<button[^>]*>Fix the login<\/button>/);
  expect(moved).not.toContain("not from the user");
  expect(shown("", [], "")).toContain("Another thread");
  const deleted = shown(link, []);
  expect(deleted).toContain("122d9a8d");
  expect(deleted).not.toContain("<button");
  expect(shown("", [{ id: "s1", title: "Fix the login" }])).not.toContain("<button");
});
