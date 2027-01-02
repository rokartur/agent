// Project priority, Unicode word boundaries and spelling limits follow T3 Code
// packages/shared/src/speech.ts and apps/server/src/speech/customWords.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., public/licenses/t3-code-MIT.txt).
import { createContext } from "react";

export const SpeechProject = createContext<string | undefined>(undefined);
export type Term = { term: string; aliases: string[] };
export const dictionaryKey = (project?: string) =>
  project ? "agent.speechProjectCustomWords.v1:" + project : "agent.speechCustomWords.v1";

const clean = (value: string) => value.trim().normalize("NFC").replace(/\s+/g, " ");
const key = (word: string) => word.toLowerCase();
export function parseDictionary(entries: unknown): Term[] | null {
  if (!Array.isArray(entries) || entries.length > 100) return null;
  const seen = new Set<string>();
  const words: Term[] = [];
  for (const entry of entries) {
    if (!entry || !Array.isArray(entry.aliases) || entry.aliases.length > 8) return null;
    const spellings: string[] = [];
    for (const input of [entry.term, ...entry.aliases]) {
      if (typeof input !== "string") return null;
      const value = clean(input);
      if (!value || value.length > 50 || seen.has(key(value))) return null;
      seen.add(key(value));
      spellings.push(value);
    }
    words.push({ term: spellings[0]!, aliases: spellings.slice(1) });
  }
  return words;
}

/** `words` with each new spelling of `text`, a list separated by commas or lines; the same array when none is new. */
export function addTerms(words: Term[], text: string) {
  const seen = new Set(words.flatMap(({ term, aliases }) => [term, ...aliases]).map(key));
  const added: Term[] = [];
  for (const part of text.split(/[,\n]/)) {
    const term = clean(part);
    if (!term || seen.has(key(term))) continue;
    seen.add(key(term));
    added.push({ term, aliases: [] });
  }
  return added.length ? [...words, ...added] : words;
}

export function dictionary(project?: string) {
  try {
    return parseDictionary(JSON.parse(localStorage.getItem(dictionaryKey(project)) ?? "[]")) ?? [];
  } catch {
    return [];
  }
}

export function vocabulary(personal: Term[], project: Term[]) {
  const lookup = new Map<string, string>();
  let count = 0;
  for (const { term, aliases } of [...project, ...personal]) {
    if (count === 100) break;
    if (lookup.has(key(term))) continue;
    count++;
    for (const word of [term, ...aliases]) {
      if (!lookup.has(key(word))) lookup.set(key(word), term);
    }
  }
  return lookup;
}

/** The words a cloud provider is told to listen for: the dictionaries' terms, the project's first, and its name. */
export function speechHints(project?: string) {
  const terms = [...new Set(vocabulary(dictionary(), project ? dictionary(project) : []).values())];
  const name = project?.split(/[\\/]/).findLast(Boolean);
  return name && !terms.includes(name) ? [name, ...terms] : terms;
}

export function correctSpeech(text: string, personal: Term[], project: Term[]) {
  const words = vocabulary(personal, project);
  if (!words.size) return text;
  const folded = new Map<string, string>();
  const fold = (term: string) => term.replaceAll("’", "'");
  const choices = [...words.keys()]
    .sort((a, b) => b.length - a.length)
    .map((word) => {
      if (!folded.has(fold(word))) folded.set(fold(word), words.get(word)!);
      return word.replace(/[.*+?^\x24{}()|[\]\\]/g, "\\$&").replace(/['’]/g, "['’]");
    });
  const neighbor = "(?![\\p{scx=Han}\\p{scx=Hiragana}\\p{scx=Katakana}])[\\p{L}\\p{M}\\p{N}\\p{Pc}]";
  const pattern = new RegExp("(?<!" + neighbor + ")(?:" + choices.join("|") + ")(?!" + neighbor + ")", "giu");
  return text
    .normalize("NFC")
    .replace(pattern, (match) => words.get(key(match)) ?? folded.get(fold(key(match))) ?? match);
}
