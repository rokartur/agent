const publicVariable = /^(?:(?:NEXT|NUXT|EXPO)_PUBLIC|PUBLIC|VITE|REACT_APP|VUE_APP|GATSBY|STORYBOOK)_/i;
const assignment = /^(?:export\s+)?([A-Za-z_]\w{0,63})\s*=\s*(["']?)([^\s"'#]+)\2(?:\s*#.*)?$/;
const formats: [RegExp, string][] = [
  [/^sk-or-v1-/, "OPENROUTER_API_KEY"],
  [/^sk-ant-oat/, "CLAUDE_CODE_OAUTH_TOKEN"],
  [/^sk-ant-/, "ANTHROPIC_API_KEY"],
  [/^sk-/, "OPENAI_API_KEY"],
  [/^(?:gh[pousr]_|github_pat_)(?=.*[a-z])(?=.*[A-Z]{2})(?=.*[0-9])/, "GITHUB_TOKEN"],
  [/^AIza/, "GOOGLE_API_KEY"],
  [/^gsk_/, "GROQ_API_KEY"],
  [/^xai-/, "XAI_API_KEY"],
  [/^hf_/, "HF_TOKEN"],
  [/^pplx-/, "PERPLEXITY_API_KEY"],
  [/^r8_/, "REPLICATE_API_TOKEN"],
  [/^[sr]k_(?:test|live)_/, "STRIPE_SECRET_KEY"],
  [/^npm_/, "NPM_TOKEN"],
  [/^lin_api_/, "LINEAR_API_KEY"],
  [/^SG\./, "SENDGRID_API_KEY"],
  [/^xox[baprs]-/, "SLACK_TOKEN"],
];

export type PastedKey = { name: string; value: string; original: string };
export function splitKeys(text: string) {
  const keys: PastedKey[] = [];
  const plain: string[] = [];
  for (const original of text.split(/\r\n?|\n/)) {
    const line = original.trim();
    const env = line.length <= 512 ? assignment.exec(line) : null;
    const value = env?.[3] ?? line;
    const type =
      value.length >= 24 && value.length <= 512 && /^[\w.-]+$/.test(value) && !publicVariable.test(env?.[1] ?? "")
        ? formats.find(([format]) => format.test(value))
        : undefined;
    if (type) keys.push({ name: env?.[1] ?? type[1], value, original });
    else plain.push(original);
  }
  return { keys, plain: plain.join("\n") };
}

/** Why `name` may not stand for `value` in a message, which keeps the name; "" when it may. */
export function nameProblem(name: string, value = "") {
  if (splitKeys(name).keys.length || (value && name === value))
    return "The name is saved in the conversation. Put the secret in the value field.";
  if (!/^[A-Za-z_]\w{0,63}$/.test(name))
    return "Use a variable name with up to 64 letters, numbers or underscores. Start with a letter or underscore.";
  return "";
}

/** What a saved key leaves in a message: its name and its file, never the value. */
export const savedKey = (name: string, path: string) =>
  name + " (saved in `" + path + "`; read it inside commands and never print it)";
export const SAVED_KEY =
  /\b([a-z_]\w{0,63}) \(saved in `([^`\r\n]+[\\/]secrets[\\/]files[\\/][a-f0-9]{32})`; read it inside commands and never print it\)/gi;

export type SavedKey = { name: string; path: string; line: string };
/** The saved keys `text` names, each file once. */
export function savedKeys(text: string): SavedKey[] {
  const keys = new Map<string, SavedKey>();
  for (const [line, name, path] of text.matchAll(SAVED_KEY)) keys.set(path!, { name: name!, path: path!, line });
  return [...keys.values()];
}

/** `text` without the line of `key` and the space or line break written after it. */
export const withoutKey = (text: string, { line }: SavedKey) =>
  text
    .replaceAll(line + " ", "")
    .replaceAll(line + "\n", "")
    .replaceAll(line, "");

/** Whether `text` points at a file of `pasted_keys.rs`, which only the computer that saved the key has. */
export const namesSavedKey = (text: string) => /[\\/]secrets[\\/]files[\\/][a-f0-9]{32}(?![a-z0-9])/i.test(text);
