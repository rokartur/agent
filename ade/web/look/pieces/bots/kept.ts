// The bots both interfaces show in the pieces: what `bots.json` holds, with times as long ago as it says.
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

export const project = "/tmp/lighthouse";

export function kept(now: number) {
  const ago = (hours: number) => now - Math.round(hours * HOUR) - 30_000;
  const bot = (id: string, name: string, avatar: number, more: object = {}) => ({
    id, name, avatar, role: "", instructions: "", command: [], account: "", project: "", access: "operate", captain: false, team: [], model: "", effort: "", mode: "",
    worktree: false, at_once: 0, daily_tokens: 0, daily_cost: 0, look_every: 0, look_starts: false, notify: "all", skills: [], tools: [], computer: { host: "", device: "", taken: false },
    group: "", state: "active", created: ago(200), updated: ago(20), ...more,
  });
  const source = (quote = "") => ({ session: "", conversation: "", message: "", quote });
  const said = (text: string, hours: number, more: object = {}) => ({ text, source: source(), at: ago(hours), by_user: false, ...more });
  const memory = (id: string, of: string, kind: string, versions: object[], more: object = {}) => ({
    id, bot: of, kind, title: "", scope: "private", project: "", versions, proposed: null, import: "", ...more,
  });
  const job = (id: string, of: string, title: string, state: string, hours: number, more: object = {}) => ({
    id, bot: of, parent: "", after: [], title, prompt: `${title}.`, session: "", state, report: "", tokens: 0, cost: 0, budget: 0, links: [], about: "", reads: [], project: "",
    worktree: false, no_merge: false, look: false, unread: false, reported: true, room: "", next: "", seq: 0, resumed: 0, created: ago(hours + 1), updated: ago(hours), ...more,
  });
  return {
    read_only: false,
    bots: [
      bot("cap", "Captain", 0x1203, { role: "Hands out the work", captain: true, team: ["ana", "bo"], look_every: 4 }),
      bot("ana", "Ana", 0x0105, { role: "Fixes what breaks", instructions: "Read the failing test first.\nThen fix the cause, not the test.", group: "Release", skills: ["tests"], at_once: 2 }),
      bot("bo", "Bo", 0x0a11, { role: "Writes the notes", group: "Release" }),
      bot("cy", "Cy the reviewer with a long name", 0x0717, { role: "Reads every pull request", state: "paused" }),
      bot("dee", "Dee", 0x0309),
    ],
    memories: [
      memory("m1", "ana", "rule", [said("Never push on a Friday.", 70, { by_user: true })]),
      memory("m2", "ana", "fact", [said("The tests run with `bun test`.", 60), said("The tests run with `bun run test`.", 30)]),
      memory("m3", "ana", "procedure", [said("1. Run the tests\n2. Read the first failure\n3. Fix it", 50)], { title: "Fix a failing test" }),
      memory("m4", "bo", "rule", [], { proposed: { text: "Write the notes in Polish.", source: source("Write them in Polish from now on."), at: ago(3), by_user: false } }),
      memory("m5", "ana", "open", [said("The flaky upload test waits for a decision.", 26)]),
      memory("m6", "ana", "summary", [said("The release branch is green since Tuesday.", 5)]),
    ],
    jobs: [
      job("j1", "ana", "Fix the upload test", "done", 2, { report: "It is fixed. The timeout was shorter than the retry.", unread: true, tokens: 48_200, cost: 0.31, links: [{ repo: "github.com/acme/lighthouse", kind: "pr", number: 7 }] }),
      job("j2", "bo", "Write the 2.4 notes", "failed", 4, { report: "The agent ended early.", unread: true }),
      job("j3", "cap", "Three tests are skipped", "suggested", 5, { report: "They were switched off in March and pass now.", unread: true }),
      job("j4", "dee", "Read the changelog", "done", 27, { report: "Nothing new.", tokens: 900 }),
    ],
    rooms: [
      {
        id: "r", name: "Release room", members: ["cap", "ana", "bo"], created: ago(90),
        messages: [
          { id: "p1", author: "", text: "@Ana is the branch ready?", attachments: [], at: ago(6) },
          { id: "p2", author: "ana", text: "Yes. Every check passes since this morning, and the notes are the only thing left.", attachments: [], at: ago(5) },
          { id: "p3", author: "", text: "@Bo write them, please.", attachments: ["/tmp/lighthouse/outline.txt"], at: ago(4) },
        ],
      },
    ],
    approvals: [
      {
        id: "a1", bot: "ana", job: "", session: "", repo: "github.com/acme/lighthouse", kind: "pr", number: 7, title: "Merge Add notes", detail: "Squashes two commits into main and leaves the branch.",
        head: "1f2e3d4c5b6a79887766", action: {}, merge: true, verdict: "open", outcome: "", told: false, at: ago(1),
      },
    ],
    log: [],
  };
}
