import { writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import type { Plugin, Rolldown } from "vite";

// How ade/web is split into files, and a check of every build against plans/ade-t3-evidence/bundling.md.

/** `ADE_GALLERY`: 1 builds the @rokartur/ui gallery (`#/components`, NAV-20) into the app, 0 leaves it out, and
 * without a value the command decides: the dev server has it, a build does not. */
export function galleryFlag(value: string | undefined): boolean | undefined {
  if (value === undefined || value === "") return undefined;
  if (value === "1") return true;
  if (value === "0") return false;
  throw new Error(
    `ADE_GALLERY is 1 to build the @rokartur/ui gallery or 0 to leave it out, not ${JSON.stringify(value)}`,
  );
}

/** Matches a JavaScript module of one of `names`, packages or scopes (`@scope/*`). A package's CSS stays with the
 * module that imports it, so the cascade keeps the order it has without groups. */
export function packages(...names: string[]) {
  const alternatives = names.map((name) =>
    name.endsWith("/*") ? `${name.slice(0, -2)}[\\\\/][^\\\\/]+` : name.replace("/", "[\\\\/]"),
  );
  const pattern = new RegExp(`[\\\\/]node_modules[\\\\/](?:${alternatives.join("|")})[\\\\/]`);
  return (id: string) => pattern.test(id) && !/\.css(?:$|\?)/.test(id);
}

const initial: Rolldown.BuiltinModuleTag[] = ["$initial"];

/** The pages (HTML entries by file name: `index`, `mobile`) whose imports reach module `id`: static imports alone, or
 * dynamic ones too (`later`). */
export function pagesOf(id: string, ctx: Rolldown.ChunkingContext, later: boolean) {
  const pages = new Set<string>();
  const seen = new Set([id]);
  for (const next of seen) {
    const info = ctx.getModuleInfo(next);
    if (!info) continue;
    if (info.isEntry) pages.add(info.id.replace(/^.*[\\/]/, "").replace(/\.html$/, ""));
    for (const importer of info.importers) seen.add(importer);
    if (later) for (const importer of info.dynamicImporters) seen.add(importer);
  }
  return [...pages].sort();
}

/** Who shares a first-frame module: pages that all load it at startup (`common`), a page at startup and another only
 * later (`later`), or one page alone (`page`). */
type Share = "common" | "later" | "page";

/** Names the file of a first-frame module of the app after the pages that load it: `index` for one page's own code,
 * `index-mobile` for code both load at startup, `index~mobile` for code `index` loads at startup and `mobile` later.
 * Returns null for a module that another kind of `share` takes. */
export function appFile(share: Share): Rolldown.CodeSplittingNameFunction {
  return (id, ctx) => {
    const startup = pagesOf(id, ctx, false);
    const later = pagesOf(id, ctx, true).filter((page) => !startup.includes(page));
    const kind: Share = startup.length > 1 ? "common" : later.length > 0 ? "later" : "page";
    return kind === share ? startup.join("-") + (later.length > 0 ? `~${later.join("-")}` : "") : null;
  };
}

/** How the app splits into files. Without groups Rolldown puts every module the first frame needs into one 3 MB entry;
 * with any group it leaves the app's shared modules in small files of their own, and a style sheet among them moves
 * ahead of `index.css`. So: one file per library, and last the app's own first-frame modules with their CSS in import
 * order, one file per set of pages that loads them (`appFile`). With one page that is one file, whose style sheet is
 * byte for byte the one a build without groups makes; with a second page (mobile.html) no page loads another's code,
 * and none runs at startup code it imports only later.
 *
 * `$initial` takes only modules an entry imports statically, so a grammar, a theme, an editor language or a demo that
 * loads on demand stays out of the first frame. CodeMirror and xterm have no tag: one file wherever they load, which is
 * on demand with the editor and the terminal. A group also takes the dependencies of its modules, so a library that
 * others use comes first by priority, and so does app code that more pages share. */
export const chunkGroups: Rolldown.CodeSplittingGroup[] = [
  // Vite's helpers for module preloads and dynamic imports: a file that uses them brings no library along.
  { name: "vite", priority: 100, test: (id) => id.startsWith("\0vite/") },
  {
    name: "react",
    tags: initial,
    priority: 90,
    test: packages("react", "react-dom", "scheduler", "use-sync-external-store"),
  },
  {
    name: "motion",
    tags: initial,
    priority: 80,
    test: packages("motion", "framer-motion", "motion-dom", "motion-utils"),
  },
  { name: "ui-sdk", tags: initial, priority: 70, test: packages("@ui-sdk/*") },
  { name: "tanstack", tags: initial, priority: 60, test: packages("@tanstack/*") },
  {
    name: "shiki",
    tags: initial,
    priority: 50,
    // The highlighter only: grammars (`@shikijs/langs`) and themes (`@shikijs/themes`) load one by one on demand.
    test: packages(
      "shiki",
      "@shikijs/core",
      "@shikijs/engine-javascript",
      "@shikijs/primitive",
      "@shikijs/types",
      "@shikijs/vscode-textmate",
      "oniguruma-parser",
      "oniguruma-to-es",
      "regex",
      "regex-recursion",
      "regex-utilities",
    ),
  },
  // `file-comments.ts` uses CodeMirror's `Text` from the diff tab, so the state stays apart from the editor's view.
  { name: "codemirror-state", priority: 45, test: packages("@codemirror/state", "@marijn/find-cluster-break") },
  {
    name: "codemirror",
    priority: 40,
    // The editor's own packages: a language (`@codemirror/lang-*`, `@lezer/<language>`) loads when a file needs it.
    test: packages(
      "codemirror",
      "@codemirror/autocomplete",
      "@codemirror/commands",
      "@codemirror/language",
      "@codemirror/language-data",
      "@codemirror/lint",
      "@codemirror/search",
      "@codemirror/streamparser",
      "@codemirror/view",
      "@lezer/common",
      "@lezer/highlight",
      "crelt",
      "style-mod",
      "w3c-keyname",
    ),
  },
  // The terminal with its addons: every terminal (the tab, provider sign-in, the bench) loads both.
  {
    name: "xterm",
    priority: 30,
    test: packages(
      "@xterm/xterm",
      "@xterm/addon-fit",
      "@xterm/addon-search",
      "@xterm/addon-serialize",
      "@xterm/addon-webgl",
    ),
  },
  { name: "ui", tags: initial, priority: 20, test: packages("@rokartur/ui", "@tabler/icons-react", "cn") },
  // ICONLY's SVGs as data URLs (icons.ts): drawn from the first frame, data rather than code.
  { name: "icons", tags: initial, priority: 10, test: (id) => id === "\0virtual:icons" },
  // No group splits a grammar: Shiki's C++ grammar (785 kB with `cpp-macro`, which only it imports) and Emacs Lisp
  // (790 kB, one rule of 752 kB) stay one file each, over Vite's limit and loaded only for code in those languages.
  // Last, the app's own modules for the first frame, the most shared first; Rolldown names a page's file after it.
  { name: appFile("common"), debugName: "app shared at startup", tags: initial, priority: 3 },
  { name: appFile("later"), debugName: "app shared later", tags: initial, priority: 2 },
  { name: appFile("page"), debugName: "app of one page", tags: initial, priority: 1 },
];

/** The group that takes module `id` when it is in the first frame (`initial`) or not, by priority and then by order,
 * as Rolldown picks; `app` for the groups named after pages (`appFile`). For tests. */
export function groupOf(id: string, initial: boolean) {
  const order = chunkGroups.map((group, index) => ({ group, index }));
  order.sort((a, b) => (b.group.priority ?? 0) - (a.group.priority ?? 0) || a.index - b.index);
  for (const { group } of order) {
    if (group.tags?.includes("$initial") && !initial) continue;
    const { test } = group;
    if (
      test === undefined ||
      (typeof test === "function" ? test(id) : typeof test === "string" ? id.includes(test) : test.test(id))
    ) {
      return typeof group.name === "string" ? group.name : "app";
    }
  }
  return null;
}

/** What a bundle needs before its first frame, and what loads later. */
export type Output = { fileName: string; size: number; startup: boolean; kind: "js" | "css" | "asset" };

type Page = { html: string; js: string[]; css: string[]; jsBytes: number; cssBytes: number };

export type BundleReport = {
  pages: Page[];
  outputs: Output[];
  /** Outputs over Vite's `chunkSizeWarningLimit`, JavaScript assets and CSS included. */
  over: (Output & { importers: string[] })[];
  /** Properties a build must keep (NAV-20, grammars on demand, each page's own code and style order); a build fails
   * on any. */
  errors: string[];
};

type Chunk = Pick<Rolldown.OutputChunk, "type" | "fileName" | "imports" | "dynamicImports" | "moduleIds" | "code"> & {
  viteMetadata?: { importedCss: Set<string> };
};
type Asset = Pick<Rolldown.OutputAsset, "type" | "fileName" | "source">;
/** The module graph (`this.getModuleInfo`), for the checks of what each page runs and of its style sheets' order. */
export type ModuleGraph = (id: string) => Pick<Rolldown.ModuleInfo, "importedIds" | "dynamicallyImportedIds"> | null;

/** Reads `bundle` the way the app loads it: each HTML page's scripts, module preloads and style sheets, then the
 * static imports of those scripts. A dynamic import is on demand. */
export function bundleReport(
  bundle: Record<string, Chunk | Asset>,
  { limit, gallery, graph }: { limit: number; gallery: boolean; graph?: ModuleGraph },
): BundleReport {
  const files = Object.values(bundle);
  const chunks = new Map(files.filter((file): file is Chunk => file.type === "chunk").map((c) => [c.fileName, c]));
  const size = (file: Chunk | Asset) =>
    file.type === "chunk"
      ? Buffer.byteLength(file.code)
      : typeof file.source === "string"
        ? Buffer.byteLength(file.source)
        : file.source.length;
  const startup = new Set<string>();
  const pages = files
    .filter((file): file is Asset => file.type === "asset" && file.fileName.endsWith(".html"))
    .map((page): Page => {
      const html = String(page.source);
      const linked = (pattern: RegExp) => [...html.matchAll(pattern)].map((match) => match[1].replace(/^\.?\//, ""));
      const js = linked(/<(?:script|link rel="modulepreload")[^>]*?(?:src|href)="([^"]+\.m?js)"/g);
      for (let i = 0; i < js.length; i++) {
        for (const next of chunks.get(js[i])?.imports ?? []) if (!js.includes(next)) js.push(next);
      }
      const css = linked(/<link rel="stylesheet"[^>]*?href="([^"]+\.css)"/g);
      for (const file of [...js, ...css]) startup.add(file);
      const bytes = (list: string[]) => list.reduce((sum, file) => sum + (bundle[file] ? size(bundle[file]) : 0), 0);
      return { html: page.fileName, js, css, jsBytes: bytes(js), cssBytes: bytes(css) };
    });
  const outputs = files.map((file): Output => ({
    fileName: file.fileName,
    size: size(file),
    startup: startup.has(file.fileName),
    kind:
      file.type === "chunk" || /\.m?js$/.test(file.fileName) ? "js" : file.fileName.endsWith(".css") ? "css" : "asset",
  }));
  // An asset such as PDF.js's worker comes from a `?url` import: the chunk names its file instead of importing it. A
  // style sheet belongs to the HTML page or to the chunk that Vite loads it with.
  const importers = (fileName: string) =>
    fileName.endsWith(".css")
      ? pages.filter((page) => page.css.includes(fileName)).map((page) => page.html)
      : [...chunks.values()]
          .filter((chunk) =>
            chunks.has(fileName)
              ? chunk.imports.includes(fileName) || chunk.dynamicImports.includes(fileName)
              : chunk.code.includes(fileName.split("/").pop()!),
          )
          .map((chunk) => chunk.fileName);
  const over = outputs
    .filter((output) => output.kind !== "asset" && output.size / 1000 > limit)
    .map((output) => ({ ...output, importers: importers(output.fileName) }));
  const errors: string[] = [];
  for (const chunk of chunks.values()) {
    const demo = chunk.moduleIds.find((id) => /[\\/]@rokartur[\\/]ui[\\/]demos[\\/]/.test(id));
    if (!gallery && demo)
      errors.push(`${chunk.fileName} carries the gallery's ${demo}: a production build leaves out NAV-20's demos`);
    const grammar = chunk.moduleIds.find((id) => /[\\/]@shikijs[\\/](?:langs|themes)[\\/]/.test(id));
    if (startup.has(chunk.fileName) && grammar)
      errors.push(`${chunk.fileName} loads ${grammar} at startup: Shiki's grammars and themes load on demand`);
  }
  if (!gallery) {
    for (const file of files) {
      if (/(?:^|\/)components-page[-.]/.test(file.fileName) && file.fileName.endsWith(".css")) {
        errors.push(`${file.fileName} is the gallery's style sheet: a production build leaves out NAV-20's demos`);
      }
    }
  }
  if (graph) for (const page of pages) errors.push(...pageErrors(page, chunks, graph));
  return { pages, outputs, over, errors };
}

/** A module of the app's own, whose code can act as it loads, rather than a library's or one of Vite's (`\0`). */
const own = (id: string) => !id.startsWith("\0") && !/[\\/]node_modules[\\/]/.test(id);

/** The modules `entry` imports, statically or (`later`) dynamically too. */
function reach(entry: string, graph: ModuleGraph, later: boolean) {
  const seen = new Set([entry]);
  for (const id of seen) {
    const info = graph(id);
    for (const next of info?.importedIds ?? []) seen.add(next);
    if (later) for (const next of info?.dynamicallyImportedIds ?? []) seen.add(next);
  }
  return seen;
}

/** The CSS modules `entry` imports statically, in the order they evaluate: dependencies first, in import order. */
function cssOrder(entry: string, graph: ModuleGraph) {
  const seen = new Set<string>();
  const order: string[] = [];
  const visit = (id: string) => {
    if (seen.has(id)) return;
    seen.add(id);
    for (const next of graph(id)?.importedIds ?? []) visit(next);
    if (id.endsWith(".css")) order.push(id);
  };
  visit(entry);
  return order;
}

/** What page `page` must keep: every file it loads carries only its own modules, a file it loads at startup only
 * modules it imports statically, and its style sheets load in the order its modules import them. */
function pageErrors(page: Page, chunks: Map<string, Chunk>, graph: ModuleGraph) {
  const entry = [...chunks.values()]
    .flatMap((chunk) => chunk.moduleIds)
    .find((id) => id.replaceAll("\\", "/").endsWith(`/${page.html}`));
  if (!entry) return [`${page.html}: no file carries its entry module`];
  const errors: string[] = [];
  const atStartup = reach(entry, graph, false);
  const ever = reach(entry, graph, true);
  const loads = [...page.js];
  for (let i = 0; i < loads.length; i++) {
    const chunk = chunks.get(loads[i]);
    for (const next of [...(chunk?.imports ?? []), ...(chunk?.dynamicImports ?? [])])
      if (!loads.includes(next)) loads.push(next);
  }
  for (const file of loads) {
    for (const id of chunks.get(file)?.moduleIds ?? []) {
      if (!own(id)) continue;
      if (!ever.has(id)) errors.push(`${page.html} loads ${file}, which carries ${id} of another page`);
      else if (page.js.includes(file) && !atStartup.has(id)) {
        errors.push(`${page.html} runs ${id} at startup (${file}), though it imports it only later`);
      }
    }
  }
  // A chunk's CSS modules make its one style sheet, in their order; across sheets the page's links set the order.
  const sheet = new Map<string, number>();
  for (const file of page.js) {
    const chunk = chunks.get(file);
    const css = [...(chunk?.viteMetadata?.importedCss ?? [])];
    if (!chunk || css.length !== 1) continue;
    for (const id of chunk.moduleIds) if (id.endsWith(".css")) sheet.set(id, page.css.indexOf(css[0]));
  }
  const order = cssOrder(entry, graph).filter((id) => (sheet.get(id) ?? -1) >= 0);
  for (let i = 1; i < order.length; i++) {
    if (sheet.get(order[i])! < sheet.get(order[i - 1])!) {
      errors.push(
        `${page.html} loads the style sheet of ${order[i]} before that of ${order[i - 1]}, which it imports first`,
      );
    }
  }
  return errors;
}

const kB = (bytes: number) => `${(bytes / 1000).toFixed(1)} kB`;

/** After every build: what each page loads before its first frame, every output over Vite's chunk limit with the files
 * that load it, and a failed build when the gallery or a grammar reaches a production bundle where it does not belong,
 * a page loads another page's code or runs code early, or its style sheets change order. `ADE_BUNDLE_REPORT=<path>`
 * also writes the whole report as JSON there. */
export function bundleCheck({ gallery }: { gallery: boolean }): Plugin {
  let limit = 500;
  return {
    name: "ade-bundle-check",
    apply: "build",
    configResolved(config) {
      limit = config.build.chunkSizeWarningLimit;
    },
    writeBundle(_options, bundle) {
      const report = bundleReport(bundle, { limit, gallery, graph: (id) => this.getModuleInfo(id) });
      const lines = report.pages.map(
        (page) =>
          `${page.html} loads ${page.js.length} scripts, ${kB(page.jsBytes)} (gzip ${kB(gzip(bundle, page.js))}), and ` +
          `${page.css.length} style sheets, ${kB(page.cssBytes)} (gzip ${kB(gzip(bundle, page.css))}), before its first frame`,
      );
      for (const output of report.over) {
        lines.push(
          `${output.fileName} ${kB(output.size)} over the ${limit} kB limit, ${output.startup ? "at startup" : "on demand"}` +
            (output.importers.length
              ? `, from ${output.importers.slice(0, 4).join(", ")}${output.importers.length > 4 ? ", …" : ""}`
              : ""),
        );
      }
      lines.push(`gallery (NAV-20) ${gallery ? "built in: ADE_GALLERY=1 or the dev server" : "left out"}`);
      this.environment.logger.info(`\n[ade-bundle-check]\n${lines.join("\n")}`);
      // Vite warns about JavaScript chunks only; a style sheet the first frame waits for counts the same.
      for (const output of report.over) {
        if (output.kind === "css" && output.startup)
          this.warn(`${output.fileName} is ${kB(output.size)} of CSS loaded before the first frame`);
      }
      const path = process.env.ADE_BUNDLE_REPORT;
      if (path) writeFileSync(path, JSON.stringify(report, null, 1));
      if (report.errors.length) this.error(report.errors.join("\n"));
    },
  };
}

function gzip(bundle: Record<string, Chunk | Asset>, files: string[]) {
  return files.reduce((sum, file) => {
    const output = bundle[file];
    if (!output) return sum;
    return sum + gzipSync(output.type === "chunk" ? output.code : output.source).length;
  }, 0);
}
