// Never shipped: environment-handoff.shots.ts serves this page with the package's Vite config and photographs the real
// ThreadHandoffDialog and ThreadHandoffBanner (V-01 in plans/ade-t3-evidence/handoff-window.md). The session is a
// script whose answers are the CLI's own texts; nothing leaves the page. `?state=` picks the scenario.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../src/index.css";
import { installAppearance } from "../src/appearance";
import { ThreadHandoffBanner, ThreadHandoffDialog } from "../src/environment-handoff";
import type { HandoffControl, HandoffReply, HandoffTransfer } from "../src/environment-handoff-model";

installAppearance();

const HOST = "workstation";
const TICKET = "7f3a9c1d";
const machines = [
  { name: HOST, label: "Workstation", icon: "desktop" },
  { name: "build-server", label: "Build server", icon: "server" },
];
const LIST: HandoffReply = {
  text: "Choose the destination computer.",
  choices: machines.map(({ name }) => ({ label: name, command: `/move ${name}` })),
};
const EMPTY: HandoffReply = { text: "No other computer is available. Configure one with /env first.", choices: [] };
const question = (text: string, accept: string): HandoffReply => ({
  text,
  choices: [
    { label: accept, command: `/move confirm ${TICKET}` },
    { label: "Cancel", command: `/move cancel ${TICKET}` },
  ],
});
const MOVE = question(
  `Move the conversation and the Git checkout and uncommitted changes on ${HOST}? This copy will remain here as read-only. Private credentials and ignored files must stay here.`,
  "Move thread",
);
const NORMAL = question(
  "Make this a normal thread? It will be able to use this computer's links and access its other sessions. Its current permission mode will stay the same.",
  "Make it a normal thread",
);
const PENDING = `Transfer pending on ${HOST}. Reconnect and use /move ${HOST} to check the receipt before continuing. Nothing will be sent again.`;
const destination = {
  host: HOST,
  session: "a1b2c3d4",
  cwd: "/home/dev/.agents/app/worktrees/demo/a1b2c3d4",
  project: "/home/dev/demo",
  scratch: false,
};

/** A reply, a rejection with the CLI's text (as Tauri rejects), or `null`: the session never answers. */
type Answer = HandoffReply | { error: string } | null;
type Scenario = {
  banner?: boolean;
  answers?: Record<string, Answer>;
  transfer?: HandoffTransfer;
  owner?: boolean;
  capable?: boolean;
};

const toQuestion = { "/move": LIST, [`/move ${HOST}`]: MOVE };
const confirm = `/move confirm ${TICKET}`;
const scenarios: Record<string, Scenario> = {
  listing: { answers: { "/move": null } },
  pick: { answers: toQuestion },
  empty: { answers: { "/move": EMPTY } },
  moving: { answers: { ...toQuestion, [confirm]: null } },
  moved: {
    answers: {
      ...toQuestion,
      [confirm]: {
        text: `Moved the conversation to ${HOST}. This copy is now read-only.`,
        moved: true,
        ...destination,
        detached: true,
        branches: ["t3code/moved/review-notes"],
      },
    },
  },
  missing: {
    answers: {
      "/move": LIST,
      [`/move ${HOST}`]: {
        error: `Project missing on ${HOST}. Choose Add project and move, or select an existing checkout.`,
      },
    },
  },
  failed: {
    answers: {
      "/move": LIST,
      [`/move ${HOST}`]: {
        error: `${HOST} does not answer on port 7311 (Connection refused (os error 61)); is it awake and running \`agent serve --tailnet\`? \`agent service install --on <host>\` sets it up over ssh.`,
      },
    },
  },
  pending: { answers: { ...toQuestion, [confirm]: { error: PENDING } } },
  continues: { transfer: { moved: destination } },
  limited: { transfer: { maxMode: "ask" }, answers: { "/move normal": NORMAL } },
  owner: { owner: false },
  update: { capable: false },
  "banner-moved": { banner: true, transfer: { moved: destination } },
  "banner-pending": {
    banner: true,
    transfer: { movePending: HOST },
    answers: { [`/move ${HOST}`]: { error: PENDING } },
  },
  "banner-limited": { banner: true, transfer: { maxMode: "ask" }, answers: { "/move normal": NORMAL } },
  "banner-unreadable": { banner: true, transfer: { movePending: "unavailable" } },
};

const name = new URLSearchParams(location.search).get("state") ?? "";
const scenario = scenarios[name];
/** What the page was asked, in order, for the script to read. */
const calls: Array<{ text: string; handoff: unknown }> = [];
Object.assign(window, { handoffCalls: calls });

const control: HandoffControl = (text, handoff) => {
  calls.push({ text, handoff });
  const answer = scenario?.answers?.[text];
  if (answer === undefined) return Promise.reject(`The script has no answer to ${text}.`);
  if (answer === null) return new Promise<HandoffReply>(() => {});
  return "error" in answer ? Promise.reject(answer.error) : Promise.resolve(answer);
};
const common = {
  transfer: scenario?.transfer ?? null,
  owner: scenario?.owner ?? true,
  capable: scenario?.capable ?? true,
  control,
  machines,
  open: () => {},
};

function Page() {
  if (!scenario) return <p role="alert">Unknown state {name}</p>;
  if (scenario.banner) return <ThreadHandoffBanner {...common} />;
  return <ThreadHandoffDialog {...common} source="local" scratch={false} manage={() => {}} close={() => {}} />;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Page />
  </StrictMode>,
);
