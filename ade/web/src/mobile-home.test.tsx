import { ToastStackProvider } from "@rokartur/ui/toast-stack";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { Row } from "./ipc";
import { SessionRows, sessionRange } from "./mobile-home";

vi.mock("./mobile-runtime", async (original) => ({
  ...(await original<typeof import("./mobile-runtime")>()),
  useKnown: () => null,
}));

function draw(count: number) {
  const rows = Array.from({ length: count }, (_, index): Row => ({
    id: String(index),
    title: `Thread ${index}`,
    cwd: "/repo",
    project: "/repo",
    project_label: "repo",
    monogram: null,
    ago: "2m",
    status: "idle",
    state: "",
    agent: "agent",
    section: "pinned",
    archived: false,
    coordinator: false,
    nested: index === 1,
    children: index === 0 ? 1 : 0,
    version: "1",
  }));
  const markup = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <ToastStackProvider>
        <SessionRows rows={rows} minutes={3} pending={new Set(["1"])} openSheet={() => {}} />
      </ToastStackProvider>
    </QueryClientProvider>,
  );
  return { markup, items: markup.match(/<li\b[^>]*>/g) ?? [] };
}

test("a short group stays in normal flow with its ages, nested sessions and offline filings", () => {
  const { markup, items } = draw(12);
  expect(items).toHaveLength(12);
  expect(markup).not.toContain("position:absolute");
  expect(items[1]).toContain('data-nested="true"');
  expect(markup).toContain("repo · agent · 5m");
  expect(markup).toContain('data-testid="pending-filing"');
});

test("a long group draws a window and gives each row its position in the full list", () => {
  const { markup, items } = draw(20_000);
  expect(items.length).toBeLessThan(40);
  expect(items[0]).toContain('aria-posinset="1" aria-setsize="20000"');
  expect(items.at(-1)).toContain('aria-posinset="20000" aria-setsize="20000"');
  expect(markup).toContain("Actions for Thread 19999");
  expect(markup).not.toContain("Actions for Thread 5000");
});

test("Tab and Shift+Tab reach the right neighbours even after scrolling away from focus", () => {
  const range = { startIndex: 50, endIndex: 52, overscan: 1, count: 100 };
  expect(sessionRange(range, 8)).toEqual([0, 7, 8, 9, 49, 50, 51, 52, 53, 99]);
  expect(sessionRange(range, 51)).toEqual([0, 49, 50, 51, 52, 53, 99]);
  expect(sessionRange(range, 99)).toEqual([0, 49, 50, 51, 52, 53, 98, 99]);
});
