import { LanguageDescription, StreamLanguage } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import type { Extension } from "@codemirror/state";
import { createHighlighterCore, type GrammarState, type HighlighterCore, type ThemeRegistration } from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";
import { bundledLanguages } from "shiki/langs";

/** The CodeMirror tag of each TextMate scope; a scope without one keeps the tag of the scope around it. */
const TAGS: [tag: string, scopes: string[]][] = [
  ["comment", ["comment"]],
  ["string", ["string", "constant.character.escape"]],
  ["number", ["constant.numeric"]],
  ["bool", ["constant.language"]],
  ["variableName.constant", ["constant", "support.constant", "entity.name.constant"]],
  ["operator", ["keyword.operator"]],
  ["keyword", ["keyword", "storage"]],
  ["variableName.function", ["entity.name.function", "support.function", "variable.function"]],
  ["tagName", ["entity.name.tag"]],
  ["attributeName", ["entity.other.attribute-name"]],
  ["typeName", ["entity.name", "entity.other.inherited-class", "support.type", "support.class"]],
  [
    "propertyName",
    ["variable.other.member", "variable.other.property", "support.variable.property", "support.type.property-name"],
  ],
  ["variableName", ["variable"]],
  ["variableName.definition", ["meta.definition.variable variable"]],
];

// Shiki answers with colors only, so in this theme a color is the place of a tag in the list above.
const colorOf = (at: number) => `#${(at + 1).toString(16).toUpperCase().padStart(6, "0")}`;
const tagOf = new Map(TAGS.map(([tag], at) => [colorOf(at), tag]));
const THEME: ThemeRegistration = {
  name: "tags",
  settings: [
    { settings: { foreground: "#FFFFFF", background: "#000000" } },
    ...TAGS.map(([, scope], at) => ({ scope, settings: { foreground: colorOf(at) } })),
  ],
};

const NAMES: Record<string, string> = { ex: "elixir", exs: "elixir", mk: "make", sol: "solidity" };

let highlighter: Promise<HighlighterCore> | undefined;

/** The colors of the file `path`: CodeMirror's own parser, else the grammar the code blocks and diffs use. */
export async function languageOf(path: string): Promise<Extension | undefined> {
  const name = path.split(/[\\/]/).at(-1)!;
  const known = LanguageDescription.matchFilename(languages, name);
  if (known) return known.load();
  const extension = name.toLowerCase().split(".").at(-1)!;
  const id = NAMES[extension] ?? extension;
  if (!Object.hasOwn(bundledLanguages, id)) return;
  highlighter ??= createHighlighterCore({
    themes: [THEME],
    langs: [],
    engine: createJavaScriptRegexEngine({ forgiving: true }),
  });
  const shiki = await highlighter;
  await shiki.loadLanguage(bundledLanguages[id as keyof typeof bundledLanguages]);
  return grammar(shiki, id);
}

type State = { grammar?: GrammarState; runs: { end: number; tag?: string }[] };

function grammar(shiki: HighlighterCore, lang: string) {
  return StreamLanguage.define<State>({
    name: lang,
    startState: () => ({ runs: [] }),
    copyState: (state) => ({ ...state }),
    token(stream, state) {
      if (stream.sol()) {
        const tokens = shiki.codeToTokensBase(stream.string, { lang, theme: "tags", grammarState: state.grammar });
        state.grammar = shiki.getLastGrammarState(tokens);
        state.runs = tokens[0]!.map(({ offset, content, color }) => ({
          end: offset + content.length,
          tag: tagOf.get(color ?? ""),
        }));
      }
      while (state.runs[0] && state.runs[0].end <= stream.pos) state.runs.shift();
      const run = state.runs[0];
      if (run) stream.pos = run.end;
      else stream.skipToEnd();
      return run?.tag ?? null;
    },
  });
}
