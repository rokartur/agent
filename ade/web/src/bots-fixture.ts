// Bots for the tests: a captain with a team, two groups, and a view built of patches.
import {
  NEW_BOT,
  NEW_JOB,
  newMemory,
  type Approval,
  type Bot,
  type BotSession,
  type BotsView,
  type Job,
} from "./bots-ipc";

export const NOW = Date.UTC(2026, 11, 21, 12);

export const bot = (id: string, patch: Partial<Bot> = {}): Bot => ({ ...NEW_BOT, id, name: id, avatar: 1, ...patch });
export const job = (id: string, of: string, patch: Partial<Job> = {}): Job => ({
  ...NEW_JOB,
  id,
  bot: of,
  title: `Job ${id}`,
  created: NOW,
  updated: NOW,
  ...patch,
});
export const session = (id: string, of: string, patch: Partial<BotSession> = {}): BotSession => ({
  id,
  bot: of,
  title: `Session ${id}`,
  project: "",
  updated: NOW,
  unread: false,
  running: false,
  asks: false,
  failed: false,
  archived: false,
  ...patch,
});
export const approval = (id: string, of: string, patch: Partial<Approval> = {}): Approval => ({
  id,
  bot: of,
  job: "",
  session: "",
  repo: "",
  kind: "pr",
  number: 1,
  title: "Merge #1",
  detail: "",
  head: "abc",
  action: null,
  merge: true,
  verdict: "open",
  outcome: "",
  told: false,
  at: NOW,
  ...patch,
});
export const rule = (id: string, of: string, proposed: string) => ({
  ...newMemory(of, "rule"),
  id,
  proposed: {
    text: proposed,
    source: { session: "", conversation: "", message: "", quote: "" },
    at: NOW,
    by_user: false,
  },
});
export const view = (patch: Partial<BotsView> = {}): BotsView => ({
  read_only: false,
  bots: [],
  memories: [],
  jobs: [],
  rooms: [],
  approvals: [],
  sessions: [],
  imports: [],
  channels: [],
  revision: 1,
  ...patch,
});
