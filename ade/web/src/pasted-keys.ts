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

/** What a message says of a secret kept in a file of `pasted_keys.rs`. */
export const savedKey = (name: string, path: string) =>
  `${name} (saved in \`${path}\`; read it inside commands and never print it)`;

/** Whether `text` points at a file of `pasted_keys.rs`, which only the computer that saved the key has. */
export const namesSavedKey = (text: string) => /[\\/]secrets[\\/]files[\\/][a-f0-9]{32}(?![a-z0-9])/i.test(text);
