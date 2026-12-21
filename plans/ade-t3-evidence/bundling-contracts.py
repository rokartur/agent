#!/usr/bin/env python3
"""Applies the bundling lane's contracts K1-K8 (plans/ade-t3-evidence/bundling.md) to an ade/web/src tree:
python3 plans/ade-t3-evidence/bundling-contracts.py ade/web/src

Every edit replaces text that must occur exactly once, so a file that moved on since the contract was drafted fails
loudly instead of being patched in the wrong place. It writes two new files: terminal-xterm.ts (below) and
editor-drafts.ts, made from the code it takes out of file-editor.tsx. What it writes is laid out as oxfmt lays it
out, so it needs no formatting pass of its own."""
import re
import sys
from pathlib import Path

src = Path(sys.argv[1])


def edit(name, *pairs):
    path = src / name
    text = path.read_text()
    for old, new in pairs:
        count = text.count(old)
        if count != 1:
            sys.exit(f"{name}: expected one occurrence, found {count}:\n{old}")
        text = text.replace(old, new)
    path.write_text(text)


def cut(name, start, end):
    """Removes the text from `start` up to, not including, `end`."""
    path = src / name
    text = path.read_text()
    if text.count(start) != 1 or text.count(end) != 1:
        sys.exit(f"{name}: no single block from {start!r} to {end!r}")
    i, j = text.index(start), text.index(end)
    path.write_text(text[:i] + text[j:])
    return text[i:j]


def edit_all(name, old, new):
    """Replaces every occurrence of `old`, of which there must be at least one."""
    path = src / name
    text = path.read_text()
    if old not in text:
        sys.exit(f"{name}: no {old!r}")
    path.write_text(text.replace(old, new))


def append(name, text):
    path = src / name
    path.write_text(path.read_text().rstrip("\n") + "\n" + text)


def after_imports(name, block):
    """Inserts `block` after the file's last import statement."""
    path = src / name
    text = path.read_text()
    last = list(re.finditer(r"(?ms)^import\b.*?;\n", text))[-1]
    path.write_text(text[: last.end()] + block + text[last.end() :])


def suspend(name, tag, fallback):
    """Wraps the one JSX element `<tag ...>` (to the line that closes it with `/>`) in a Suspense boundary."""
    path = src / name
    lines = path.read_text().split("\n")
    starts = [i for i, line in enumerate(lines) if re.search(rf"<{tag}\b", line)]
    if len(starts) != 1:
        sys.exit(f"{name}: expected one <{tag}>, found {len(starts)}")
    start = starts[0]
    end = next(i for i in range(start, len(lines)) if lines[i].rstrip().endswith("/>"))
    indent = re.match(r"\s*", lines[start]).group(0)
    body = ["  " + line for line in lines[start : end + 1]]
    lines[start : end + 1] = [f'{indent}<Suspense fallback={{<p role="status">{fallback}</p>}}>', *body, f"{indent}</Suspense>"]
    path.write_text("\n".join(lines))


# 1. index.css: the gallery's styles leave the app's style sheet (components-page.css keeps them). Without them
# Tailwind scans only the items index.css names, so it must name every item the app imports: what
# `bunx rokartur-ui sources` adds, after the last @rokartur/ui line (menu and tabs on 2026-12-20).
edit("index.css", ('@import "@rokartur/ui/sources/demos.css";\n', ""))
css = (src / "index.css").read_text()
imported = set()
for f in src.rglob("*"):
    if f.suffix in (".ts", ".tsx", ".js", ".jsx"):
        imported |= {m for m in re.findall(r'from\s*["\']@rokartur/ui/([\w-]+)["\']', f.read_text()) if m != "motion"}
missing = sorted(i for i in imported if f'"@rokartur/ui/sources/{i}.css"' not in css)
lines = css.split("\n")
anchor = max(i for i, line in enumerate(lines) if re.match(r'^@import "@rokartur/ui/(styles|sources/[\w-]+)\.css"', line))
lines[anchor + 1:anchor + 1] = [f'@import "@rokartur/ui/sources/{i}.css";' for i in missing]
(src / "index.css").write_text("\n".join(lines))
print("index.css: added sources for", ", ".join(missing) or "none")

# 2. router.tsx: NAV-20, the gallery's route only in a build that has the gallery.
edit(
    "router.tsx",
    (
        """// 412 demos in chunks of their own: only this page loads them.
const componentsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/components",
  validateSearch: (search): { theme: "light" | "dark" } => ({ theme: search.theme === "dark" ? "dark" : "light" }),
  loader: async () => (await import("./components-page")).loadDemos(),
  component: lazyRouteComponent(() => import("./components-page"), "ComponentsPage"),
});
""",
        """// NAV-20: the @rokartur/ui gallery, 412 demos in chunks of their own, is a test page. Only a build with
// ADE_GALLERY=1 or the dev server has the route; a production build drops it with its page, demos and styles.
const componentsRoute = () =>
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/components",
    validateSearch: (search): { theme: "light" | "dark" } => ({ theme: search.theme === "dark" ? "dark" : "light" }),
    loader: async () => (await import("./components-page")).loadDemos(),
    component: lazyRouteComponent(() => import("./components-page"), "ComponentsPage"),
  });
""",
    ),
    ("    componentsRoute,\n", "    ...(__ADE_GALLERY__ ? [componentsRoute()] : []),\n"),
)

# 3. workspace.tsx: quit flushes the editor's drafts without CodeMirror; the pages over the panes load on first visit.
edit(
    "workspace.tsx",
    ('import { flushEditorDrafts } from "./file-editor";\n', 'import { flushEditorDrafts } from "./editor-drafts";\n'),
    ('import { ActivityPage } from "./activity-page";\n', ""),
    ('import { SettingsPage } from "./settings-page";\n', ""),
    ('import { ForgePage } from "./forge-page";\n', ""),
    ('import { ProjectsPage } from "./projects-page";\n', ""),
    (
        'const UsagePage = lazy(async () => ({ default: (await import("./usage-page")).UsagePage }));\n',
        """const UsagePage = lazy(async () => ({ default: (await import("./usage-page")).UsagePage }));
// The pages open one at a time over the panes (NAV-19): each loads on its first visit, not with the first frame.
const SettingsPage = lazy(async () => ({ default: (await import("./settings-page")).SettingsPage }));
const ProjectsPage = lazy(async () => ({ default: (await import("./projects-page")).ProjectsPage }));
const ActivityPage = lazy(async () => ({ default: (await import("./activity-page")).ActivityPage }));
const ForgePage = lazy(async () => ({ default: (await import("./forge-page")).ForgePage }));
""",
    ),
    (
        '        <div className="fixed inset-x-0 top-[52px] bottom-0 z-20 flex bg-background">\n',
        '        <div className="fixed inset-x-0 top-[52px] bottom-0 z-20 flex bg-background">\n'
        '          <Suspense fallback={<p role="status">Opening…</p>}>\x00open\n',
    ),
    (
        "        </div>\n      )}\n      {holding !== null && <QuitOverlay",
        "          </Suspense>\x00close\n        </div>\n      )}\n      {holding !== null && <QuitOverlay",
    ),
)
# The pages move two spaces in, under the boundary, as oxfmt lays them out.
lines = (src / "workspace.tsx").read_text().split("\n")
open_at = next(i for i, line in enumerate(lines) if line.endswith("\x00open"))
close_at = next(i for i, line in enumerate(lines) if line.endswith("\x00close"))
lines[open_at], lines[close_at] = lines[open_at].removesuffix("\x00open"), lines[close_at].removesuffix("\x00close")
lines[open_at + 1 : close_at] = ["  " + line if line.strip() else line for line in lines[open_at + 1 : close_at]]
(src / "workspace.tsx").write_text("\n".join(lines))

# 4. file-editor.tsx: the drafts move to editor-drafts.ts; the names stay exported here for file-editor.test.ts.
drafts = cut("file-editor.tsx", "const recoveryWrites = new Set", "type OpenEditor = {")
assert "export async function flushEditorDrafts" in drafts and "export function recoveryWriter" in drafts, drafts
edit(
    "file-editor.tsx",
    (
        'import { editorAppearance } from "./editor-appearance";\n',
        'import { editorAppearance } from "./editor-appearance";\nimport { recoveryWriter } from "./editor-drafts";\n',
    ),
    (
        'import type { OpenFile } from "./files-tab";\n',
        'import type { OpenFile } from "./files-tab";\n\nexport { flushEditorDrafts, recoveryWriter } from "./editor-drafts";\n',
    ),
)
if "saveEditorDraft(" not in (src / "file-editor.tsx").read_text():
    edit("file-editor.tsx", ("saveEditorDraft, ", ""))
if (src / "editor-drafts.ts").exists():
    sys.exit(f"editor-drafts.ts already exists in {src}")
(src / "editor-drafts.ts").write_text(
    """import { readEditorDraft, saveEditorDraft } from "./ipc";

// The editor's recovery copies, apart from CodeMirror: quit flushes them whether or not the editor ever loaded
// (file-editor.tsx loads with the first file opened for editing).

"""
    + drafts.rstrip("\n")
    + "\n"
)

# 5. files-tab.tsx: the editor loads with the first file opened for editing; the tab fetches it as it shows.
edit(
    "files-tab.tsx",
    (
        'import { useEffect, useRef, useState, type ReactNode } from "react";\n',
        'import { lazy, Suspense, useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";\n',
    ),
    ('import { FileEditor } from "./file-editor";\n', ""),
    (
        'export { fileTree } from "./file-explorer";\n',
        """export { fileTree } from "./file-explorer";

/** The editor and CodeMirror load with the first file opened for editing, not with the window. The tab starts the
 * download as it shows, so a file picked from it opens without waiting for it. */
const loadEditor = () => import("./file-editor");
const FileEditor = lazy(async () => ({ default: (await loadEditor()).FileEditor }));
""",
    ),
    (
        "  const [revision, setRevision] = useState(0);\n  useEffect(() => {\n    if (!visible || listing.isError) return;\n",
        """  useEffect(() => {
    // A failed download shows where the editor would open.
    if (visible) loadEditor().catch(() => undefined);
  }, [visible]);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (!visible || listing.isError) return;
""",
    ),
)
edit_all("files-tab.tsx", "<FileEditor key=", "<Editor key=")
# `<Editor` is shorter than `<FileEditor`: a `return (…)` that now fits in oxfmt's 120 columns goes on one line.
text = (src / "files-tab.tsx").read_text()
text = re.sub(
    r"(?m)^( *)return \(\n *(<Editor key=[^\n]*/>)\n *\);$",
    lambda m: one if len(one := f"{m.group(1)}return {m.group(2)};") <= 120 else m.group(0),
    text,
)
(src / "files-tab.tsx").write_text(text)
append(
    "files-tab.tsx",
    """
/** The editor once its code has loaded (`loadEditor`). */
function Editor(props: ComponentProps<typeof FileEditor>) {
  return (
    <Suspense
      fallback={
        <p role="status" className="p-4 text-sm text-secondary">
          Loading…
        </p>
      }
    >
      <FileEditor {...props} />
    </Suspense>
  );
}
""",
)

# 6. terminal-view.tsx: xterm, its addons and styles load with the first terminal shown (terminal-xterm.ts).
edit(
    "terminal-view.tsx",
    (
        """import "@xterm/xterm/css/xterm.css";
import { Button } from "@rokartur/ui/button";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { SerializeAddon } from "@xterm/addon-serialize";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
""",
        """import { Button } from "@rokartur/ui/button";
import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import type { SerializeAddon } from "@xterm/addon-serialize";
import type { Terminal } from "@xterm/xterm";
""",
    ),
    (
        "const open = new Map<string, Open>();\n",
        """const open = new Map<string, Open>();
/** xterm, its addons and styles (terminal-xterm.ts): they load with the first terminal shown, not with the window. */
let xterm: typeof import("./terminal-xterm") | undefined;
const loadXterm = async () => (xterm ??= await import("./terminal-xterm"));
""",
    ),
    (
        """ * changes the PTY's row count solely because the original window first measured a fallback font. */
export function TerminalView(props: TerminalProps) {
  const [measured, setMeasured] = useState(() => document.fonts.check(terminalFont()));
""",
        """ * changes the PTY's row count solely because the original window first measured a fallback font. xterm itself loads
 * meanwhile (`loadXterm`). */
export function TerminalView(props: TerminalProps) {
  const [measured, setMeasured] = useState(() => document.fonts.check(terminalFont()));
  const [loaded, setLoaded] = useState(() => xterm !== undefined);
  const [failed, setFailed] = useState<string | null>(null);
""",
    ),
    (
        """  }, [measured]);
  return measured ? <OpenedTerminal {...props} /> : <p role="status">Opening terminal…</p>;
}
""",
        """  }, [measured]);
  useEffect(() => {
    if (loaded) return;
    let active = true;
    void loadXterm().then(
      () => {
        if (active) setLoaded(true);
      },
      (error: unknown) => {
        if (active) setFailed(String(error));
      },
    );
    return () => {
      active = false;
    };
  }, [loaded]);
  if (failed)
    return (
      <p role="alert" className="p-2 text-sm text-danger">
        The terminal could not load: {failed}
      </p>
    );
  return measured && loaded ? <OpenedTerminal {...props} /> : <p role="status">Opening terminal…</p>;
}
""",
    ),
    (
        "  if (!shown.serialize) term.loadAddon((shown.serialize = new SerializeAddon()));\n",
        "  if (!shown.serialize) term.loadAddon((shown.serialize = new xterm!.SerializeAddon()));\n",
    ),
    (
        """function start(terminal: string, cwd: string | null) {
  const element = document.createElement("div");
""",
        """function start(terminal: string, cwd: string | null) {
  // TerminalView renders a terminal only once xterm has loaded.
  const { Terminal, FitAddon, SearchAddon, WebglAddon } = xterm!;
  const element = document.createElement("div");
""",
    ),
)

# 7. tab-content.tsx: a diff, the files and a workspace HTML document load with the first tab of their kind.
edit(
    "tab-content.tsx",
    ('import { DiffTab } from "./diff-tab";\n', ""),
    ('import { FilesTab, type OpenFile } from "./files-tab";\n', 'import type { OpenFile } from "./files-tab";\n'),
    ('import { WorkspaceHtmlDocument } from "./file-preview";\n', ""),
    (
        "\ntype Actions = {",
        """
// A diff, the files and a workspace HTML document load with the first tab of their kind, not with the window.
const DiffTab = lazy(async () => ({ default: (await import("./diff-tab")).DiffTab }));
const FilesTab = lazy(async () => ({ default: (await import("./files-tab")).FilesTab }));
const WorkspaceHtmlDocument = lazy(async () => ({ default: (await import("./file-preview")).WorkspaceHtmlDocument }));

type Actions = {""",
    ),
)
suspend("tab-content.tsx", "DiffTab", "Opening the diff…")
suspend("tab-content.tsx", "WorkspaceHtmlDocument", "Opening the document…")
suspend("tab-content.tsx", "FilesTab", "Opening files…")

# 8. composer.tsx: a question form loads with the first question an agent asks.
edit("composer.tsx", ('import { QuestionForm } from "./question-form";\n', ""))
path = src / "composer.tsx"
text = path.read_text()
react = re.search(r'^import \{ ([^}]*) \} from "react";$', text, re.M)
names = [n.strip() for n in react.group(1).split(",")]
names = [n for n in ("lazy", "Suspense") if n not in names] + names
path.write_text(text[: react.start()] + f'import {{ {", ".join(names)} }} from "react";' + text[react.end() :])
after_imports(
    "composer.tsx",
    """
// A question form loads with the first question an agent asks, not with the window.
const QuestionForm = lazy(async () => ({ default: (await import("./question-form")).QuestionForm }));
""",
)
suspend("composer.tsx", "QuestionForm", "Loading the question…")

if (src / "terminal-xterm.ts").exists():
    sys.exit(f"terminal-xterm.ts already exists in {src}")
(src / "terminal-xterm.ts").write_text(
    """// xterm, its addons and styles: terminal-view.tsx loads them with the first terminal shown, not with the window.
import "@xterm/xterm/css/xterm.css";

export { FitAddon } from "@xterm/addon-fit";
export { SearchAddon } from "@xterm/addon-search";
export { SerializeAddon } from "@xterm/addon-serialize";
export { WebglAddon } from "@xterm/addon-webgl";
export { Terminal } from "@xterm/xterm";
"""
)
print("applied")
