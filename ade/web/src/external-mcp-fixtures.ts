// What the "Use Agent in another app (MCP)" tests draw and count: a view as `ade/tauri/src/external_mcp.rs` sends
// it, with made-up apps, addresses and ids. No real app, receiver, sign-in or code is in here.
import { MINUTE, NOW } from "./client-access-fixtures";
import type { ExternalMcpView, LevelView, PendingView, SubscriptionView, ToolView } from "./external-mcp-ipc";

export const READ = "orchestration:read";
export const OPERATE = "orchestration:operate";

/** An id with the shape of a sign-in's, 22 characters of base64url, that no computer made. */
export const REQUEST = "test-request-0000-aaaa";
export const OTHER_REQUEST = "test-request-0000-bbbb";

export const tool = (over: Partial<ToolView> = {}): ToolView => ({
  name: "agent_thread_list",
  title: "List threads",
  scope: READ,
  full: false,
  read_only: true,
  offered: true,
  limited: false,
  ...over,
});

/** Six of the tools of `ade/tauri/src/external_mcp/tools.rs`: three that read, three that act. */
export const TOOLS: ToolView[] = [
  tool(),
  tool({ name: "agent_thread_read", title: "Read a thread" }),
  tool({ name: "agent_pending_request", title: "Answer an agent's question", read_only: false }),
  tool({ name: "agent_thread_launch", title: "Start a thread", scope: OPERATE, read_only: false }),
  tool({ name: "agent_thread_send", title: "Send a message to a thread", scope: OPERATE, read_only: false }),
  tool({ name: "agent_project_create", title: "Add a project", scope: OPERATE, full: true, read_only: false }),
];

export const pending = (over: Partial<PendingView> = {}): PendingView => ({
  id: REQUEST,
  app: "Example Assistant",
  redirect: "127.0.0.1:53111",
  loopback: true,
  asked: [READ, OPERATE],
  created: NOW - MINUTE,
  expires: NOW + 9 * MINUTE,
  ...over,
});

export const subscription = (over: Partial<SubscriptionView> = {}): SubscriptionView => ({
  id: "s1",
  client: "c9",
  event: "thread.run_settled",
  url: "https://hooks.example.com/agent",
  expires: NOW + 40 * MINUTE,
  last_delivery: 0,
  last_error: "",
  ...over,
});

const level = (id: LevelView["level"], title: string, scopes: string[]): LevelView => ({
  level: id,
  title,
  description: `What ${title} lets an app do.`,
  scopes,
  full: id === "full-access",
});

/** What `oauth::levels` offers without a managed policy. */
export const LEVELS: LevelView[] = [
  level("read-only", "Read only", [READ]),
  level("ask", "Supervised", [READ, OPERATE]),
  level("accept-edits", "Auto-accept edits", [READ, OPERATE]),
  level("auto", "Auto", [READ, OPERATE]),
  level("full-access", "Full access", [READ, OPERATE]),
];

export const mcp = (over: Partial<ExternalMcpView> = {}): ExternalMcpView => ({
  problem: "",
  pending: [],
  webhooks: { enabled: false, origins: [], subscriptions: [], lease_minutes: 60 },
  tools: TOOLS,
  scopes: [READ, OPERATE],
  levels: LEVELS,
  events: ["thread.run_settled", "thread.needs_input", "thread.input_resolved"],
  feeds: 0,
  streams: 0,
  pending_minutes: 10,
  now: NOW,
  ...over,
});
