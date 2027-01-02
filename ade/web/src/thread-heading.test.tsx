import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { SessionInfo } from "./ipc";
import { VIEWS_KEY } from "./sidebar-prefs";
import { ThreadHeading } from "./thread-heading";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("./icon", () => ({ Icon: () => null, Glyph: () => null, Brand: () => null, SurfaceGlyph: () => null }));

const child = { id: "child", title: "Run the tests", project: "/src/app", folder: "app" } as SessionInfo;

function crumb(parent: string, threads: { id: string; title: string }[]) {
  const client = new QueryClient();
  client.setQueryData(["sessions"], [child, ...threads]);
  client.setQueryData(VIEWS_KEY, { sessions: [{ id: "child", parent, forked_from: "" }], labels: [] });
  const page = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ThreadHeading session={child} inline={false} open={() => undefined}>
        {null}
      </ThreadHeading>
    </QueryClientProvider>,
  );
  return /<li data-crumb="origin">.*?<\/li>/.exec(page)?.[0];
}

test("a thread another one started has a link to it in the header, until that one is deleted", () => {
  const link = crumb("parent", [{ id: "parent", title: "Fix the login" }]);
  expect(link).toMatch(/<button[^>]*aria-label="Open parent thread: Fix the login"/);
  const deleted = crumb("parent", []);
  expect(deleted).toContain("Parent thread");
  expect(deleted).not.toContain("<button");
  expect(crumb("", [])).toBeUndefined();
});
