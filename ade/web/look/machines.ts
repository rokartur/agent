// Answers in place of the host's, so that a settings page is drawn over the fixtures its own tests use.
import { createElement, type ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockIPC } from "@tauri-apps/api/mocks";

export function answered(answers: Record<string, unknown>, page: ReactNode) {
  mockIPC((command) => answers[command] ?? null, { shouldMockEvents: true });
  const inside = createElement("div", { style: { padding: 24, width: 720 } }, page);
  return createElement(QueryClientProvider, { client: new QueryClient() }, inside);
}
