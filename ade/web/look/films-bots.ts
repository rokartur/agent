// A home with bots for the films: the team of e2e/bots.e2e.ts, none of which works.
import { mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join, resolve } from "node:path";
import { seedIndex } from "../e2e/app";
import { standIn } from "../e2e/stand-in";
import { avatarOf } from "../src/bots-figures";
import { session, type Scene } from "./scenes";

const TEAM = [
  { id: "otto", name: "otto", role: "Plans the week", avatar: avatarOf("star", "violet"), captain: true },
  { id: "content", name: "content", role: "Leads content", avatar: avatarOf("flower", "pink"), captain: true },
  { id: "studio", name: "content studio", role: "Edits, sound and production", avatar: avatarOf("cat", "purple") },
  { id: "scout", name: "scout", role: "Finds ideas", avatar: avatarOf("bear", "teal"), group: "Discovery" },
  { id: "radar", name: "radar", role: "Watches numbers", avatar: avatarOf("ghost", "red"), group: "Discovery" },
];

export const botsHere: Scene = {
  size: [1100, 780],
  seed: (home) => {
    mkdirSync(join(home, "bin"), { recursive: true });
    standIn(join(home, "bin"), "agent", [process.execPath, resolve("e2e/fixtures/bot-agent.cjs")]);
    mkdirSync(join(home, ".agents", "app", "bots"), { recursive: true });
    writeFileSync(join(home, ".agents", "app", "bots", "bots.json"), JSON.stringify({ bots: TEAM }));
    seedIndex(home, [session(home, "a", "My own thread", 1)]);
  },
  env: (home) => ({ PATH: `${join(home, "bin")}${delimiter}${process.env.PATH}`, BOT_AGENT_LOG: join(home, "agent-log") }),
};
