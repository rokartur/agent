// On the Studio, in ade/web: bun grammars.ts writes assets/syntax/grammars.pack, the TextMate grammars and
// the two GitHub themes of the installed Shiki for src/textmate.rs.
import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { bundledLanguages, bundledThemes, type LanguageRegistration } from "shiki";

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

await pack();
