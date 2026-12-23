export function isCommand(text: string) {
  // Mirrors CLI is_command_name. A slash inside the first word indicates a path.
  return /^\/[^\s/]+(?:\s|$)/u.test(text);
}

// Keep in sync with the "Alias of" rows of BUILTIN_COMMANDS in cli/src/tui/commands.rs. The composer decides by a
// command's name (a fresh start waits for /clear, /git has a panel of its own), so an alias becomes that name first.
const ALIASES = new Map([
  ["new", "clear"],
  ["rename", "rename-title"],
  ["branch", "clone"],
  ["add-dir", "workspace add"],
  ["approvals", "permissions"],
  ["cost", "usage"],
  ["diff", "git"],
  ["ps", "tasks"],
]);

export function canonicalCommand(text: string) {
  return text.replace(/^\/([a-z-]+)(?=\s|$)/u, (typed, name: string) => {
    const command = ALIASES.get(name);
    return command ? "/" + command : typed;
  });
}

export function requiresConfirmation(category: string, value: string) {
  return (
    category === "mode" &&
    ["full-access", "bypasspermissions", "full access", "full", "yolo"].includes(value.trim().toLowerCase())
  );
}

// Window-local commands do not depend on the session worker. Without an explicit policy
// a slash command stays in the composer's private queue until the active turn ends.
export function waitsForTurn(text: string, commands: readonly { name: string; wait_for_turn: boolean | null }[]) {
  if (text.trim() === "/voice" || text.trim() === "/detach") return false;
  const name = text.slice(1).split(/\s/u, 1)[0];
  return commands.find((command) => command.name === name)?.wait_for_turn ?? true;
}
