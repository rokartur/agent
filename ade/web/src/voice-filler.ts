/** Remove whole hesitation sounds, never parts of words or the user's correction cue. */
export function withoutFillers(text: string, language: string, cue: string) {
  const tokens = new Set(["uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm", "хм", "ммм"]);
  const byLanguage: Record<string, string[]> = { en: ["um", "eh", "ah"], de: ["äh", "ähm"], fr: ["euh"] };
  for (const word of byLanguage[language.toLowerCase().split("-")[0]] ?? []) tokens.add(word);
  for (const word of cue.trim().toLowerCase().split(/\s+/)) tokens.delete(word);
  return text
    .replace(/([\p{L}\p{M}\p{N}_]+)[,.]?/gu, (all: string, word: string) => (tokens.has(word.toLowerCase()) ? "" : all))
    .replace(/[ \t]+([.,!?;:])/g, "$1")
    .replace(/[ \t]{2,}/g, " ")
    .trim();
}

/** Whether `engine` is a place away from this device: a linked environment or a cloud provider. */
export const awayEngine = (engine: string | null) =>
  !!engine && (engine.startsWith("environment:") || cloudEngine(engine));
export const cloudEngine = (engine: string | null) =>
  engine === "openai" || engine === "xai" || engine === "openrouter" || engine === "elevenlabs";

/** Apple Speech owns silence detection and word selection. Apply dictionary
 * aliases to that transcript only when a cleanup pass has been requested. */
export function transcriptWords(
  raw: string,
  engine: string | null,
  language: string,
  removeFillers: boolean,
  cue: string,
  withCleanup: boolean,
  spell: (words: string) => string,
) {
  if (engine === "apple") return withCleanup ? spell(raw) : raw;
  if (engine !== "whisper" && engine !== "fake" && !awayEngine(engine)) return raw;
  return spell(removeFillers ? withoutFillers(raw, language, cue) : raw);
}
