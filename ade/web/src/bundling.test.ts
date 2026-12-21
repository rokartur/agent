import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Rolldown } from "vite";
import { afterEach, expect, test, vi } from "vitest";
import { appFile, bundleReport, galleryFlag, groupOf, packages, type ModuleGraph } from "../bundling.ts";
import viteConfig from "../vite.config.ts";

// plans/ade-t3-evidence/bundling.md: how the app splits into files and what every build checks.

const nm = (path: string) => `/repo/ade/web/node_modules/${path}`;
const src = import.meta.dirname;
const sources = () =>
  readdirSync(src, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.[jt]sx?$/.test(file))
    .map((file) => ({ file, text: readFileSync(join(src, file), "utf8") }));

afterEach(() => void vi.unstubAllEnvs());

test("ADE_GALLERY builds the gallery in with 1 and leaves it out with 0; without it the command decides", () => {
  expect(galleryFlag(undefined)).toBeUndefined();
  expect(galleryFlag("")).toBeUndefined();
  expect(galleryFlag("1")).toBe(true);
  expect(galleryFlag("0")).toBe(false);
  expect(() => galleryFlag("yes")).toThrow(
    'ADE_GALLERY is 1 to build the @rokartur/ui gallery or 0 to leave it out, not "yes"',
  );
});

test("a build leaves the gallery out unless ADE_GALLERY=1, and the dev server has it (NAV-20)", async () => {
  const define = async (command: "build" | "serve") =>
    (await viteConfig({ command, mode: command === "build" ? "production" : "development" })).define;
  vi.stubEnv("ADE_GALLERY", "");
  expect(await define("build")).toEqual({ __ADE_GALLERY__: "false" });
  expect(await define("serve")).toEqual({ __ADE_GALLERY__: "true" });
  vi.stubEnv("ADE_GALLERY", "1");
  expect(await define("build")).toEqual({ __ADE_GALLERY__: "true" });
  vi.stubEnv("ADE_GALLERY", "0");
  expect(await define("serve")).toEqual({ __ADE_GALLERY__: "false" });
});

test("each library of the first frame has a file; what loads on demand joins none of them", () => {
  expect(groupOf(nm("react-dom/cjs/react-dom-client.production.js"), true)).toBe("react");
  expect(groupOf(nm(".bun/react@19.2.0/node_modules/react/index.js"), true)).toBe("react");
  expect(groupOf("C:\\repo\\ade\\web\\node_modules\\react\\index.js", true)).toBe("react");
  expect(groupOf(nm("@tanstack/react-query/build/modern/index.js"), true)).toBe("tanstack");
  expect(groupOf(nm("@ui-sdk/core/dist/index.js"), true)).toBe("ui-sdk");
  expect(groupOf(nm("motion-dom/dist/es/index.mjs"), true)).toBe("motion");
  expect(groupOf(nm("shiki/dist/core.mjs"), true)).toBe("shiki");
  expect(groupOf(nm("@rokartur/ui/components/ui/button.tsx"), true)).toBe("ui");
  expect(groupOf("\0virtual:icons", true)).toBe("icons");
  expect(groupOf("\0vite/preload-helper.js", false)).toBe("vite");
  // A package matches by its whole name.
  expect(groupOf(nm("react-hotkeys-hook/dist/index.js"), true)).toBe("app");
  expect(groupOf(nm("regexpu-core/rewrite-pattern.js"), true)).toBe("app");
  // On demand: a grammar, a theme, an editor language, a demo, a page.
  expect(groupOf(nm("@shikijs/langs/dist/python.mjs"), false)).toBeNull();
  expect(groupOf(nm("@shikijs/themes/dist/github-dark.mjs"), false)).toBeNull();
  expect(groupOf(nm("@codemirror/lang-python/dist/index.js"), false)).toBeNull();
  expect(groupOf(nm("@rokartur/ui/demos/button.tsx"), false)).toBeNull();
  expect(groupOf("/repo/ade/web/src/settings-page.tsx", false)).toBeNull();
  // A grammar a larger one embeds stays with it: no group splits what loads together.
  expect(groupOf(nm("@shikijs/langs/dist/cpp-macro.mjs"), false)).toBeNull();
  // CodeMirror and xterm are one file wherever they load.
  expect(groupOf(nm("@codemirror/view/dist/index.js"), false)).toBe("codemirror");
  expect(groupOf(nm("@codemirror/state/dist/index.js"), true)).toBe("codemirror-state");
  expect(groupOf(nm("@xterm/xterm/lib/xterm.mjs"), false)).toBe("xterm");
  expect(groupOf(nm("@xterm/addon-webgl/lib/addon-webgl.mjs"), false)).toBe("xterm");
  // A library's style sheet stays with the module that imports it, where the cascade expects it.
  expect(packages("@xterm/xterm")(nm("@xterm/xterm/css/xterm.css"))).toBe(false);
  expect(groupOf(nm("@xterm/xterm/css/xterm.css"), false)).toBeNull();
  expect(groupOf("/repo/ade/web/src/index.css", true)).toBe("app");
});

/** Rolldown's view of `imports` while it splits files: each module's importers, the HTML pages as entries. */
function chunking(imports: Record<string, { static?: string[]; dynamic?: string[] }>): Rolldown.ChunkingContext {
  const by = (id: string, kind: "static" | "dynamic") =>
    Object.keys(imports).filter((from) => imports[from][kind]?.includes(id));
  return {
    getModuleInfo: (id) =>
      ({
        id,
        isEntry: id.endsWith(".html"),
        importers: by(id, "static"),
        dynamicImporters: by(id, "dynamic"),
      }) as Rolldown.ModuleInfo,
  };
}

/** The file of each module, as the three `app` groups name it; exactly one of them takes a module. */
const appFiles = (ctx: Rolldown.ChunkingContext, ids: string[]) =>
  Object.fromEntries(
    ids.map((id) => [id, (["common", "later", "page"] as const).flatMap((share) => appFile(share)(id, ctx) ?? [])]),
  );

test("with one page the app's first-frame code is one file", () => {
  const ctx = chunking({
    "/web/index.html": { static: ["/web/src/main.tsx"] },
    "/web/src/main.tsx": {
      static: ["/web/src/index.css", "/web/src/workspace.tsx"],
      dynamic: ["/web/src/settings-page.tsx"],
    },
    "/web/src/workspace.tsx": { static: ["/web/src/tab-content.tsx"] },
    // A cycle, as the app has them.
    "/web/src/tab-content.tsx": { static: ["/web/src/workspace.tsx"] },
  });
  expect(
    appFiles(ctx, ["/web/index.html", "/web/src/main.tsx", "/web/src/index.css", "/web/src/tab-content.tsx"]),
  ).toEqual({
    "/web/index.html": ["index"],
    "/web/src/main.tsx": ["index"],
    "/web/src/index.css": ["index"],
    "/web/src/tab-content.tsx": ["index"],
  });
});

test("with a second page each set of pages that loads a first-frame module has a file of its own", () => {
  const ctx = chunking({
    "/web/index.html": { static: ["\0vite/modulepreload-polyfill.js", "/web/src/main.tsx"] },
    "/web/mobile.html": { static: ["\0vite/modulepreload-polyfill.js", "/web/src/mobile-main.tsx"] },
    "/web/src/main.tsx": { static: ["/web/src/index.css", "/web/src/workspace.tsx", "/web/src/format.ts"] },
    "/web/src/workspace.tsx": { static: ["/web/src/tab-content.tsx"] },
    "/web/src/mobile-main.tsx": {
      static: ["/web/src/format.ts", "/web/src/mobile-ipc.ts"],
      dynamic: ["/web/src/mobile-app.tsx"],
    },
    "/web/src/mobile-app.tsx": { static: ["/web/src/index.css", "/web/src/tab-content.tsx"] },
  });
  expect(
    appFiles(ctx, [
      "/web/src/main.tsx",
      "/web/src/workspace.tsx",
      "/web/src/tab-content.tsx",
      "/web/src/index.css",
      "/web/src/format.ts",
      "\0vite/modulepreload-polyfill.js",
      "/web/src/mobile-main.tsx",
      "/web/src/mobile-ipc.ts",
    ]),
  ).toEqual({
    // The window's own code: the phone never loads it.
    "/web/src/main.tsx": ["index"],
    "/web/src/workspace.tsx": ["index"],
    // The window's first frame, and the phone's once it has paired: never in the phone's startup files.
    "/web/src/tab-content.tsx": ["index~mobile"],
    "/web/src/index.css": ["index~mobile"],
    // Both first frames.
    "/web/src/format.ts": ["index-mobile"],
    "\0vite/modulepreload-polyfill.js": ["index-mobile"],
    // The phone's own.
    "/web/src/mobile-main.tsx": ["mobile"],
    "/web/src/mobile-ipc.ts": ["mobile"],
  });
});

type Chunk = {
  type: "chunk";
  fileName: string;
  code: string;
  imports: string[];
  dynamicImports: string[];
  moduleIds: string[];
  viteMetadata: { importedCss: Set<string> };
};
type Asset = { type: "asset"; fileName: string; source: string };

function chunk(
  fileName: string,
  { code = "", imports = [] as string[], dynamicImports = [] as string[], moduleIds = [] as string[], css = "" } = {},
): Chunk {
  return {
    type: "chunk",
    fileName,
    code,
    imports,
    dynamicImports,
    moduleIds,
    viteMetadata: { importedCss: new Set(css ? [css] : []) },
  };
}
const asset = (fileName: string, source: string): Asset => ({ type: "asset", fileName, source });
/** An HTML page as Vite writes it: the entry script, module preloads, then style sheets. */
function page(fileName: string, [entry, ...preloads]: string[], sheets: string[]) {
  return asset(
    fileName,
    `<!doctype html><html><head><script type="module" crossorigin src="/${entry}"></script>` +
      preloads.map((file) => `<link rel="modulepreload" crossorigin href="/${file}">`).join("") +
      sheets.map((file) => `<link rel="stylesheet" crossorigin href="/${file}">`).join("") +
      "</head></html>",
  );
}
const bundleOf = (...files: (Chunk | Asset)[]) => Object.fromEntries(files.map((file) => [file.fileName, file]));

test("the report follows each page's scripts and their static imports; a dynamic import loads on demand", () => {
  const bundle = bundleOf(
    page("index.html", ["assets/index-a.js", "assets/react-b.js"], ["assets/index-c.css"]),
    chunk("assets/index-a.js", {
      code: "a".repeat(1_000),
      imports: ["assets/react-b.js", "assets/vite-d.js"],
      dynamicImports: ["assets/viewer-e.js"],
    }),
    chunk("assets/react-b.js", { code: "b".repeat(200_000) }),
    chunk("assets/vite-d.js", { code: "d" }),
    chunk("assets/viewer-e.js", {
      code: 'new URL("pdf.worker-f.mjs", import.meta.url)',
      dynamicImports: ["assets/cpp-g.js"],
    }),
    chunk("assets/cpp-g.js", { code: "g".repeat(600_000), moduleIds: [nm("@shikijs/langs/dist/cpp.mjs")] }),
    asset("assets/pdf.worker-f.mjs", "f".repeat(1_300_000)),
    asset("assets/index-c.css", "c".repeat(700_000)),
    asset("assets/inter-h.woff2", "h".repeat(800_000)),
  );
  const report = bundleReport(bundle, { limit: 500, gallery: false });
  expect(report.pages).toEqual([
    {
      html: "index.html",
      js: ["assets/index-a.js", "assets/react-b.js", "assets/vite-d.js"],
      css: ["assets/index-c.css"],
      jsBytes: 201_001,
      cssBytes: 700_000,
    },
  ]);
  // JavaScript and CSS over the limit, chunks and assets alike, with the files that load them; a font is no code.
  expect(report.over.map(({ fileName, kind, startup, importers }) => [fileName, kind, startup, importers])).toEqual([
    ["assets/cpp-g.js", "js", false, ["assets/viewer-e.js"]],
    ["assets/pdf.worker-f.mjs", "js", false, ["assets/viewer-e.js"]],
    ["assets/index-c.css", "css", true, ["index.html"]],
  ]);
  expect(report.errors).toEqual([]);
});

test("a production build fails when the gallery or a grammar gets where it does not belong", () => {
  const bundle = bundleOf(
    page("index.html", ["assets/index-a.js"], []),
    chunk("assets/index-a.js", { moduleIds: [nm("@shikijs/themes/dist/github-dark.mjs")] }),
    chunk("assets/button-b.js", { moduleIds: [nm("@rokartur/ui/demos/button.tsx")] }),
    asset("assets/components-page-c.css", ""),
  );
  expect(bundleReport(bundle, { limit: 500, gallery: false }).errors).toEqual([
    `assets/index-a.js loads ${nm("@shikijs/themes/dist/github-dark.mjs")} at startup: Shiki's grammars and themes load on demand`,
    `assets/button-b.js carries the gallery's ${nm("@rokartur/ui/demos/button.tsx")}: a production build leaves out NAV-20's demos`,
    "assets/components-page-c.css is the gallery's style sheet: a production build leaves out NAV-20's demos",
  ]);
  // With the gallery (ADE_GALLERY=1) its demos and styles belong; a grammar at startup still does not.
  expect(bundleReport(bundle, { limit: 500, gallery: true }).errors).toHaveLength(1);
});

/** Two pages: the window, and the phone's client that loads the shared views after pairing. */
const imports: Record<string, { s?: string[]; d?: string[] }> = {
  "/web/index.html": { s: ["/web/src/main.tsx"] },
  "/web/mobile.html": { s: ["/web/src/mobile-main.tsx"] },
  "/web/src/main.tsx": { s: ["/web/src/index.css", "/web/src/appearance.ts"] },
  "/web/src/appearance.ts": { s: ["/web/src/appearance.css"] },
  "/web/src/mobile-main.tsx": { d: ["/web/src/mobile-app.tsx"] },
  "/web/src/mobile-app.tsx": { s: ["/web/src/index.css", "/web/src/appearance.ts"] },
};
const graph: ModuleGraph = (id) => ({
  importedIds: imports[id]?.s ?? [],
  dynamicallyImportedIds: imports[id]?.d ?? [],
});
const desktop = ["/web/index.html", "/web/src/main.tsx"];
const shared = ["/web/src/index.css", "/web/src/appearance.ts", "/web/src/appearance.css"];
const phone = ["/web/mobile.html", "/web/src/mobile-main.tsx"];

test("each page loads only its own code, runs at startup only what it imports statically, and keeps its style order", () => {
  const bundle = bundleOf(
    page("index.html", ["assets/index-a.js", "assets/index~mobile-s.js"], ["assets/index~mobile-s.css"]),
    page("mobile.html", ["assets/mobile-b.js"], []),
    chunk("assets/index-a.js", { imports: ["assets/index~mobile-s.js"], moduleIds: desktop }),
    chunk("assets/index~mobile-s.js", { moduleIds: shared, css: "assets/index~mobile-s.css" }),
    chunk("assets/mobile-b.js", { dynamicImports: ["assets/mobile-app-c.js"], moduleIds: phone }),
    chunk("assets/mobile-app-c.js", { imports: ["assets/index~mobile-s.js"], moduleIds: ["/web/src/mobile-app.tsx"] }),
  );
  expect(bundleReport(bundle, { limit: 500, gallery: false, graph }).errors).toEqual([]);
});

test("one file for both pages' first frames runs each page's entry on the other", () => {
  // What a single `app` group made of index.html and mobile.html.
  const bundle = bundleOf(
    page("index.html", ["assets/app-a.js"], ["assets/app-a.css"]),
    page("mobile.html", ["assets/app-a.js"], ["assets/app-a.css"]),
    chunk("assets/app-a.js", {
      dynamicImports: ["assets/mobile-app-c.js"],
      moduleIds: [...desktop, ...shared, ...phone],
      css: "assets/app-a.css",
    }),
    chunk("assets/mobile-app-c.js", { moduleIds: ["/web/src/mobile-app.tsx"] }),
  );
  const errors = bundleReport(bundle, { limit: 500, gallery: false, graph }).errors;
  expect(errors).toContain("index.html loads assets/app-a.js, which carries /web/src/mobile-main.tsx of another page");
  expect(errors).toContain("mobile.html loads assets/app-a.js, which carries /web/src/main.tsx of another page");
  expect(errors).toContain(
    "mobile.html runs /web/src/index.css at startup (assets/app-a.js), though it imports it only later",
  );
});

test("a style sheet that loads ahead of the one its modules import first fails the build", () => {
  const bundle = bundleOf(
    page("index.html", ["assets/index-a.js", "assets/theme-t.js"], ["assets/theme-t.css", "assets/index-a.css"]),
    chunk("assets/index-a.js", {
      imports: ["assets/theme-t.js"],
      moduleIds: [...desktop, "/web/src/index.css"],
      css: "assets/index-a.css",
    }),
    chunk("assets/theme-t.js", {
      moduleIds: ["/web/src/appearance.ts", "/web/src/appearance.css"],
      css: "assets/theme-t.css",
    }),
  );
  expect(bundleReport(bundle, { limit: 500, gallery: false, graph }).errors).toEqual([
    "index.html loads the style sheet of /web/src/appearance.css before that of /web/src/index.css, which it imports first",
  ]);
});

test("only the gallery brings the demos and their styles (NAV-20)", () => {
  expect(readFileSync(join(src, "index.css"), "utf8")).not.toContain("@rokartur/ui/sources/demos.css");
  // A static import would make `bunx rokartur-ui sources` put demos.css back into index.css.
  const imported = sources().filter(({ text }) => /from\s*["']@rokartur\/ui\/demos["']/.test(text));
  expect(imported.map(({ file }) => file)).toEqual([]);
});

test("index.css names the sources of every @rokartur/ui item the app imports, so Tailwind generates its classes", () => {
  const css = readFileSync(join(src, "index.css"), "utf8");
  const missing = new Set<string>();
  for (const { text } of sources()) {
    for (const [, id] of text.matchAll(/(?:from\s*|import\(\s*)["']@rokartur\/ui\/([\w-]+)["']/g)) {
      // The demos come with the gallery's own components-page.css; the motion presets have no markup.
      if (id !== "demos" && id !== "motion" && !css.includes(`"@rokartur/ui/sources/${id}.css"`)) missing.add(id);
    }
  }
  // `bunx rokartur-ui sources` adds the line of each static import; a dynamic import needs it by hand.
  expect([...missing].sort().map((id) => `@import "@rokartur/ui/sources/${id}.css";`)).toEqual([]);
});
