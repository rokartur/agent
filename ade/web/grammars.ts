// On the Studio, in ade/web: bun grammars.ts pack writes assets/syntax/grammars.pack, the TextMate grammars and
// the two GitHub themes of the installed Shiki for src/textmate.rs. bun grammars.ts expect <folder> writes
// <folder>/shiki.json, the colors Shiki gives each file there, which the tests of src/highlight.rs compare with.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { extname, join } from "node:path";
import { gzipSync } from "node:zlib";
import { bundledLanguages, bundledThemes, createHighlighterCore, type LanguageRegistration } from "shiki";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";

const THEMES = { light: "github-light-default", dark: "github-dark-default" } as const;

async function pack() {
  const grammars = new Map<string, LanguageRegistration>();
  const names: Record<string, string> = {};
  for (const [id, load] of Object.entries(bundledLanguages)) {
    const registrations = (await load()).default;
    for (const grammar of registrations) grammars.set(grammar.name, grammar);
    names[id] = registrations.at(-1)!.name;
  }
  const blobs: Buffer[] = [];
  const index: Record<string, unknown> = {};
  let offset = 0;
  for (const [name, { embeddedLangs, embeddedLangsLazy, displayName, aliases, ...grammar }] of [...grammars].sort(
    ([a], [b]) => (a < b ? -1 : 1),
  )) {
    // As pairs: their order decides between two injections of one priority, and an object's is lost in Rust.
    const injections = Object.entries((grammar as { injections?: Record<string, unknown> }).injections ?? {});
    const blob = gzipSync(JSON.stringify({ ...grammar, injections }), { level: 9 });
    index[name] = {
      at: [offset, blob.length],
      scope: grammar.scopeName,
      embedded: embeddedLangs ?? [],
      inject: grammar.injectTo ?? [],
    };
    blobs.push(blob);
    offset += blob.length;
  }
  const themes = await Promise.all(
    Object.values(THEMES).map(async (id) => {
      const theme = (await bundledThemes[id]()).default;
      return { foreground: theme.colors!["editor.foreground"], rules: theme.tokenColors };
    }),
  );
  const head = gzipSync(JSON.stringify({ names, grammars: index, themes }), { level: 9 });
  const length = Buffer.alloc(4);
  length.writeUInt32LE(head.length);
  writeFileSync("../assets/syntax/grammars.pack", Buffer.concat([length, head, ...blobs]));
  console.log(`${grammars.size} grammars, ${Object.keys(names).length} names, ${offset + head.length + 4} bytes`);
}

/** Each file's lines as runs [text, light, dark], neighbours of one color joined and blank text left out. */
async function expect(folder: string) {
  const files: Record<string, [string, string, string][][]> = {};
  for (const file of readdirSync(folder).sort()) {
    const lang = extname(file).slice(1);
    if (lang === "json" && file === "shiki.json") continue;
    if (!(lang in bundledLanguages)) continue;
    // One highlighter a file, so no language another file loaded colors this one's embedded parts.
    const highlighter = await createHighlighterCore({
      themes: Object.values(THEMES).map((id) => bundledThemes[id]()),
      langs: [bundledLanguages[lang as keyof typeof bundledLanguages]()],
      engine: createJavaScriptRegexEngine({ forgiving: true }),
    });
    const { tokens } = highlighter.codeToTokens(readFileSync(join(folder, file), "utf8"), {
      lang,
      themes: THEMES,
      defaultColor: false,
    });
    files[file] = tokens.map((line) =>
      line.reduce<[string, string, string][]>((runs, token) => {
        const style = token.htmlStyle as Record<string, string>;
        const [light, dark] = [style["--shiki-light"]!.toLowerCase(), style["--shiki-dark"]!.toLowerCase()];
        const last = runs.at(-1);
        if (last && last[1] === light && last[2] === dark) last[0] += token.content;
        else runs.push([token.content, light, dark]);
        return runs;
      }, []),
    );
    highlighter.dispose();
  }
  writeFileSync(join(folder, "shiki.json"), `${JSON.stringify(files)}\n`);
  console.log(`${Object.keys(files).length} files`);
}

if (process.argv[2] === "pack") await pack();
else await expect(process.argv[3]!);
