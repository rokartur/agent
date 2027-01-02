import { translate } from "./internationalization";
import type { Command } from "./ipc";

export const GOAL_HINT = "objective | pause | resume | clear";
export type GoalAdapter = "codex" | "acp" | "unsupported" | undefined;
export function goalAdapter(
  command: readonly string[],
  served: boolean,
  version: string | undefined,
  commands: readonly Pick<Command, "name">[],
): GoalAdapter {
  if (served || command[0] === "terminal") return;
  if (command.includes("app-server")) return "codex";
  const names = command.map((name) =>
    name
      .split(/[\\/]/)
      .at(-1)
      ?.toLowerCase()
      .replace(/\.(exe|cmd|cjs|js)$/, ""),
  );
  const opencode = names.some((name) => name === "opencode" || name === "opencode-ai");
  if (
    !opencode &&
    !names.some(
      (name) =>
        name === "claude-agent-acp" ||
        name === "claude-code-acp" ||
        name === "antigravity" ||
        name === "antigravity-acp" ||
        name === "agy",
    )
  )
    return;
  if (opencode) {
    const match = /^v?(\d+)\.(\d+)\.(\d+)(?:\+.*)?$/.exec(version ?? "");
    if (!match) return "unsupported";
    const [, a, b, c] = match;
    if (Number(a) < 2 || (Number(a) === 2 && (Number(b) < 2 || (Number(b) === 2 && Number(c) < 5))))
      return "unsupported";
  }
  return commands.some((command) => command.name === "goal") ? "acp" : "unsupported";
}

export function parseGoal(text: string) {
  const match = /^\/goal(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (!match) return null;
  const objective = match[1]?.trim() ?? "";
  if (!objective) return { action: "status", objective: "" } as const;
  if (objective === "resume" || objective === "pause" || objective === "clear")
    return { action: objective, objective: "" } as const;
  return { action: "set", objective } as const;
}

export function goalMenu(adapter: GoalAdapter, commands: Command[]): Command[] {
  if (!adapter) return commands;
  if (adapter === "unsupported") return commands.filter(({ name }) => name !== "goal");
  const existing = commands.find(({ name }) => name === "goal");
  const goal = {
    name: "goal",
    description: existing?.description || translate("Set, check or manage a thread goal"),
    hint: GOAL_HINT,
    wait_for_turn: false,
  };
  return existing ? commands.map((item) => (item === existing ? goal : item)) : [...commands, goal];
}
