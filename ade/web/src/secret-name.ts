import { splitKeys } from "./pasted-keys";

export type NameProblem = "secret" | "invalid" | "taken";

/** A known key format, or a long run that mixes cases and digits: no variable is named like that. */
export const looksLikeSecret = (text: string) =>
  splitKeys(text).keys.length > 0 || /^(?=.*[a-z])(?=.*[A-Z])(?=.*\d)\S{20,}$/u.test(text.trim());

/** Why `name` cannot name a secret of the message that already has the names `taken`, or null. */
export function nameProblem(name: string, value: string, taken: readonly string[]): NameProblem | null {
  if (looksLikeSecret(name) || (name !== "" && name === value)) return "secret";
  if (!/^[A-Za-z_]\w{0,63}$/u.test(name)) return "invalid";
  return taken.includes(name) ? "taken" : null;
}

/** The name and the value of a pasted `API_KEY=value` line, or of a key whose format says what it is. */
export function pastedSecret(text: string): { name: string; value: string } | null {
  const { keys, plain } = splitKeys(text.trim());
  if (keys.length === 1 && !plain.trim()) return { name: keys[0]!.name, value: keys[0]!.value };
  const line = /^(?:export\s+)?([A-Z_][A-Z0-9_]{0,63})=(["']?)([^\s"'=][^\s"']*)\2$/u.exec(text.trim());
  return line && { name: line[1]!, value: line[3]! };
}
